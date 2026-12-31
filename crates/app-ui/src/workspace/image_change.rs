//! New images made from saved ones: resized, converted, split, compared or with a watermark. The
//! originals stay; everything new goes to the library like a screenshot.
use super::*;
use crate::ui::{InputEvent, InputState, WindowExt as _};
use app_core::{CaptureFormatPolicy, CaptureImageQuality, ImageSize, Watermark, WatermarkColor, WatermarkPlace};
use gpui::PlatformTextSystem;
use std::sync::atomic::{AtomicBool, Ordering};

const PICTURE: [u32; 2] = [560, 300];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ImageChange {
    Resize,
    Convert,
    Split,
    Watermark,
}

impl ImageChange {
    pub(super) const ALL: [Self; 4] = [Self::Resize, Self::Convert, Self::Split, Self::Watermark];

    /// For the menu; the dots say that a dialog follows.
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Resize => "Resize…",
            Self::Convert => "Convert…",
            Self::Split => "Split into parts…",
            Self::Watermark => "Watermark…",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Resize => "Resize",
            Self::Convert => "Convert",
            Self::Split => "Split into parts",
            Self::Watermark => "Watermark",
        }
    }
}

#[derive(Clone)]
pub(crate) struct ChangeSource {
    source: StyleSource,
    name: Box<str>,
    size: [u32; 2],
}

impl ChangeSource {
    pub(super) fn file(entry: &app_core::HistoryEntry) -> Self {
        Self {
            source: StyleSource::File(entry.path.clone()),
            name: stem(&entry.path),
            size: [entry.width, entry.height],
        }
    }

    pub(super) fn pixels(shot: &CapturedImage) -> Self {
        Self {
            source: StyleSource::Pixels(shot.pixels.clone()),
            name: stem(&shot.png_path),
            size: [shot.width, shot.height],
        }
    }
}

fn stem(path: &std::path::Path) -> Box<str> {
    path.file_stem().unwrap_or_default().to_string_lossy().into()
}

/// What is done to every image.
#[derive(Clone, PartialEq)]
enum Recipe {
    Resize(ImageSize),
    Convert(CaptureFormatPolicy),
    Split(u32, u32),
    Watermark(Watermark),
}

type Fonts = Option<Arc<dyn PlatformTextSystem>>;

/// Draws the text or reads the picture; the picture is read once for all images.
struct Stamp {
    fonts: Fonts,
    picture: Option<image::RgbaImage>,
}

impl Stamp {
    fn draw(
        &mut self,
        mark: &Watermark,
        image: &mut image::RgbaImage,
        cancelled: &impl Fn() -> bool,
    ) -> anyhow::Result<()> {
        if mark.use_picture {
            if self.picture.is_none() {
                let path = PathBuf::from(&mark.picture);
                self.picture = Some(app_core::load_saved_image(&path, cancelled)?);
            }
            let picture = self.picture.as_ref();
            return mark.draw(image, |_| Ok(picture.cloned().unwrap_or_default()), cancelled);
        }
        let fonts = self.fonts.clone();
        mark.draw(
            image,
            |height| {
                let fonts = fonts
                    .ok_or_else(|| anyhow::anyhow!("Native text renderer is unavailable"))?;
                // A line is about a third higher than its font; the rest is scaled.
                let sizes = crate::caption::TEXT_SIZES;
                let size = (height * 3 / 4).clamp(*sizes.start(), *sizes.end());
                let stamp = crate::caption::rasterize(
                    fonts.as_ref(),
                    mark.text.trim().to_owned(),
                    crate::caption::TextStyle {
                        size,
                        color: mark.color.rgb(),
                        bold: true,
                        ..Default::default()
                    },
                    cancelled,
                )
                .map_err(anyhow::Error::msg)?
                .stamp;
                let [_, red, green, blue] = stamp.color.to_be_bytes();
                let mut pixels = image::RgbaImage::new(stamp.width, stamp.height);
                for (pixel, alpha) in pixels.pixels_mut().zip(stamp.mask.iter()) {
                    pixel.0 = [red, green, blue, *alpha];
                }
                Ok(pixels)
            },
            cancelled,
        )
    }
}

impl Recipe {
    /// Hands over every new image with what its name gets after the one of the source.
    fn make(
        &self,
        source: Arc<image::RgbaImage>,
        stamp: &mut Stamp,
        cancelled: &impl Fn() -> bool,
        mut done: impl FnMut(&str, image::RgbaImage) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        match self {
            Self::Resize(size) => {
                let size = size.of([source.width(), source.height()])?;
                let resized = app_core::resize_image(&source, size, cancelled)?;
                drop(source);
                done(&format!(" {}x{}", size[0], size[1]), resized)
            }
            Self::Convert(_) => done("", Arc::unwrap_or_clone(source)),
            Self::Split(columns, rows) => {
                let size = [source.width(), source.height()];
                let parts = app_core::image_parts(size, *columns, *rows)?;
                for (index, part) in parts.into_iter().enumerate() {
                    anyhow::ensure!(!cancelled(), app_core::CaptureError::Canceled);
                    let cut = image::imageops::crop_imm(
                        source.as_ref(),
                        part.x,
                        part.y,
                        part.width,
                        part.height,
                    );
                    done(&format!(" part {:02}", index + 1), cut.to_image())?;
                }
                Ok(())
            }
            Self::Watermark(mark) => {
                let mut image = Arc::unwrap_or_clone(source);
                stamp.draw(mark, &mut image, cancelled)?;
                done(" watermark", image)
            }
        }
    }

    /// The same on a small copy; a split shows its lines.
    fn preview(&self, small: &image::RgbaImage, fonts: Fonts) -> anyhow::Result<image::RgbaImage> {
        let mut picture = small.clone();
        match self {
            Self::Watermark(mark) => {
                Stamp { fonts, picture: None }.draw(mark, &mut picture, &|| false)?;
            }
            Self::Split(columns, rows) => {
                let (width, height) = picture.dimensions();
                let line = |at: u32, size: u32, count: u32| {
                    (1..count).any(|index| {
                        let edge = (u64::from(index) * u64::from(size) / u64::from(count)) as u32;
                        at + 1 >= edge && at <= edge
                    })
                };
                let columns: Vec<_> = (0..width).map(|x| line(x, width, *columns)).collect();
                for (y, row) in picture.rows_mut().enumerate() {
                    let whole = line(y as u32, height, *rows);
                    for (x, pixel) in row.enumerate() {
                        if whole || columns[x] {
                            // Visible on light and dark pictures.
                            let light = (x + y) / 4 % 2 == 0;
                            pixel.0 = if light { [255; 4] } else { [225, 29, 72, 255] };
                        }
                    }
                }
            }
            Self::Resize(_) | Self::Convert(_) => {}
        }
        Ok(picture)
    }
}

struct ChangeWork {
    recipe: Recipe,
    sources: Vec<ChangeSource>,
    fonts: Fonts,
    database: PathBuf,
    format_catalog: format_catalog::FormatCatalog,
    naming: app_core::CaptureNaming,
    folder: PathBuf,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct ChangeReport {
    made: usize,
    canceled: bool,
    failures: Vec<String>,
}

impl ChangeWork {
    /// One image after the other, so never more than one source and its result are in memory.
    fn run(self) -> Result<ChangeReport, String> {
        let policy = match self.recipe {
            Recipe::Convert(policy) => policy,
            _ => self.format_catalog.load().map_err(|error| format!("{error:#}"))?.capture,
        };
        let library = app_core::HistoryLibrary::new(self.database.clone());
        let cancelled = || self.cancel.load(Ordering::Relaxed);
        let mut stamp = Stamp { fonts: self.fonts.clone(), picture: None };
        let mut report = ChangeReport::default();
        for source in &self.sources {
            if cancelled() {
                break;
            }
            let mut made = 0;
            let result = source.source.clone().load().map_err(anyhow::Error::msg).and_then(
                |pixels| {
                    self.recipe.make(pixels, &mut stamp, &cancelled, |suffix, mut pixels| {
                        if matches!(policy, CaptureFormatPolicy::Jpeg { .. }) {
                            app_core::flatten_on_white(&mut pixels);
                        }
                        let details = app_core::NameDetails {
                            width: pixels.width(),
                            height: pixels.height(),
                            ..Default::default()
                        };
                        let path = self.naming.path_for_copy(
                            &self.folder,
                            &format!("{}{suffix}", source.name),
                            details,
                            policy.extension(),
                            Some(&self.database),
                        )?;
                        if let Some(folder) = path.parent() {
                            app_core::CaptureSettings::ensure_output_directory(folder)?;
                        }
                        let shot = made_image(Arc::new(pixels), path);
                        let saved = library.save_capture(&shot, &shot.png_path, policy, cancelled)?;
                        made += 1;
                        if let Err(error) =
                            app_core::record_capture_thumbnail(&library, &saved.path, &shot.pixels)
                        {
                            tracing::warn!(%error, "the preview for the library was not stored");
                        }
                        Ok(())
                    })
                },
            );
            report.made += made;
            if let Err(error) = result
                && !cancelled()
            {
                report.failures.push(format!("{}: {error:#}", source.name));
            }
        }
        report.canceled = cancelled();
        Ok(report)
    }
}

impl ChangeReport {
    fn status(&self) -> String {
        let mut status = match self.made {
            0 => "No new image was made.".to_owned(),
            1 => "1 new image saved. The original is kept.".to_owned(),
            made => format!("{made} new images saved. Originals are kept."),
        };
        if self.canceled {
            status.insert_str(0, "Canceled · ");
        }
        for failure in self.failures.iter().take(3) {
            status.push('\n');
            status.push_str(failure);
        }
        if self.failures.len() > 3 {
            status.push_str("\nOnly the first three errors are shown.");
        }
        status
    }
}

struct ChangeDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    kind: ImageChange,
    sources: Vec<ChangeSource>,
    /// Percent, width, height or both.
    size_by: usize,
    format: usize,
    /// Percent or width and height, quality, or columns and rows.
    numbers: [gpui::Entity<InputState>; 2],
    text: gpui::Entity<InputState>,
    watermark: Watermark,
    /// Reduced copy of the first image; the preview never needs the full one again.
    small: Option<Arc<image::RgbaImage>>,
    shown: Option<(Recipe, Arc<gpui::RenderImage>)>,
    /// The recipe that could not be shown is not tried again until it changes.
    failed: Option<(Recipe, String)>,
    working: bool,
    _changes: Vec<gpui::Subscription>,
}

const FORMATS: [&str; 4] = ["PNG", "JPEG", "WebP", "WebP (lossless)"];

impl ChangeDialog {
    fn new(
        owner: &gpui::Entity<CaptureWorkspace>,
        kind: ImageChange,
        sources: Vec<ChangeSource>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let app = owner.read(cx);
        let watermark = app.preferences.watermark.clone();
        let quality = app.jpeg_quality.to_string();
        let first = match kind {
            ImageChange::Resize => "50".into(),
            ImageChange::Convert => quality,
            _ => "2".into(),
        };
        let mut number = |value: String| {
            cx.new(|cx| {
                InputState::new(window, cx).default_value(value).validate(|value, _| {
                    value.len() <= 5 && value.bytes().all(|byte| byte.is_ascii_digit())
                })
            })
        };
        let numbers = [number(first), number("1".into())];
        let text = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(watermark.text.clone())
                .placeholder(tr("Text of the watermark"))
                .validate(|value, _| value.len() <= 512 && !value.chars().any(char::is_control))
        });
        let mut changes: Vec<_> = [&numbers[0], &numbers[1], &text]
            .map(|input| {
                cx.subscribe_in(input, window, |this: &mut Self, _, event, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.watermark.text = this.text.read(cx).value().to_string();
                        this.refresh(window, cx);
                        cx.notify();
                    }
                })
            })
            .into();
        // Buttons follow what the app is doing.
        changes.push(cx.observe(owner, |_, _, cx| cx.notify()));
        Self {
            owner: owner.downgrade(),
            kind,
            sources,
            size_by: 0,
            format: 0,
            numbers,
            text,
            watermark,
            small: None,
            shown: None,
            failed: None,
            working: false,
            _changes: changes,
        }
    }

    fn number(&self, index: usize, cx: &App) -> u32 {
        self.numbers[index].read(cx).value().parse().unwrap_or(0)
    }

    /// Nothing while the choices are incomplete, or why they cannot be used.
    fn recipe(&self, cx: &App) -> Result<Recipe, String> {
        let (first, second) = (self.number(0, cx), self.number(1, cx));
        let size = self.sources[0].size;
        match self.kind {
            ImageChange::Resize => {
                if first == 0 || (self.size_by == 3 && second == 0) {
                    return Err("Enter a size greater than zero.".into());
                }
                let size_to = match self.size_by {
                    0 => ImageSize::Percent(first),
                    1 => ImageSize::Width(first),
                    2 => ImageSize::Height(first),
                    _ => ImageSize::Exact(first, second),
                };
                size_to.of(size).map_err(|error| error.to_string())?;
                Ok(Recipe::Resize(size_to))
            }
            ImageChange::Convert => {
                let quality = || {
                    u8::try_from(first)
                        .ok()
                        .and_then(|quality| CaptureImageQuality::new(quality).ok())
                        .ok_or("Quality must be 1–100.")
                };
                Ok(Recipe::Convert(match self.format {
                    0 => CaptureFormatPolicy::Png,
                    1 => CaptureFormatPolicy::Jpeg { quality: quality()? },
                    2 => CaptureFormatPolicy::WebpLossy { quality: quality()? },
                    _ => CaptureFormatPolicy::WebpLossless,
                }))
            }
            ImageChange::Split => {
                app_core::image_parts(size, first, second).map_err(|error| error.to_string())?;
                Ok(Recipe::Split(first, second))
            }
            ImageChange::Watermark => {
                if !self.watermark.ready() {
                    return Err(if self.watermark.use_picture {
                        "Choose a picture for the watermark."
                    } else {
                        "Enter the text of the watermark."
                    }
                    .into());
                }
                Ok(Recipe::Watermark(self.watermark.clone()))
            }
        }
    }

    fn has_preview(&self) -> bool {
        matches!(self.kind, ImageChange::Split | ImageChange::Watermark)
    }

    /// Prepares the preview for the current choices; changes meanwhile are picked up afterwards.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.working || !self.has_preview() {
            return;
        }
        let recipe = self.recipe(cx).ok();
        let tried = self.failed.as_ref().map(|(tried, _)| tried);
        let shown = self.shown.as_ref().map(|(shown, _)| shown);
        if self.small.is_some() && (recipe.is_none() || recipe.as_ref() == shown)
            || recipe.is_some() && recipe.as_ref() == tried
        {
            return;
        }
        self.working = true;
        let small = self.small.clone();
        let source = self.sources[0].source.clone();
        let fonts = fonts(cx);
        // Without complete choices the image itself is shown.
        let shown = recipe.unwrap_or(Recipe::Convert(CaptureFormatPolicy::Png));
        cx.spawn_in(window, async move |this, cx| {
            let work = shown.clone();
            let result = cx
                .background_spawn(async move {
                    let small = match small {
                        Some(small) => small,
                        None => {
                            let pixels = source.load()?;
                            let [width, height] =
                                fit_inside([pixels.width(), pixels.height()], PICTURE);
                            Arc::new(image::imageops::thumbnail(pixels.as_ref(), width, height))
                        }
                    };
                    let picture = work.preview(&small, fonts).map_err(|error| format!("{error:#}"));
                    Ok::<_, String>((small, picture.map(thumbnail_render_image)))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                let picture = result.and_then(|(small, picture)| {
                    this.small = Some(small);
                    picture
                });
                match picture {
                    Ok(picture) => {
                        this.failed = None;
                        if let Some((_, previous)) = this.shown.replace((shown, picture)) {
                            window.drop_image(previous).ok();
                        }
                    }
                    Err(error) => this.failed = Some((shown, error)),
                }
                if this.small.is_some() {
                    this.refresh(window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn choose_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Choose a PNG, JPEG or WebP image as watermark")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = dialog.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                if let Some(path) = paths.pop() {
                    this.watermark.picture = path.to_string_lossy().into_owned();
                    this.refresh(window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn number_input(&self, index: usize, label: &'static str, cx: &App) -> gpui::Div {
        div().flex().flex_col().gap_1().child(hint(cx, label).text_xs()).child(
            div().w(px(84.)).child(
                Input::new(&self.numbers[index])
                    .id(["image-change-first", "image-change-second"][index])
                    .small()
                    .aria_label(tr(label)),
            ),
        )
    }

    fn choice(
        &self,
        index: usize,
        label: &'static str,
        labels: Vec<gpui::SharedString>,
        selected: usize,
        pick: impl Fn(&mut Self, usize) + 'static,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div().flex().flex_col().gap_1().child(hint(cx, label).text_xs()).child(choice_menu(
            cx,
            ("image-change", index),
            label.into(),
            labels,
            selected,
            false,
            move |this: &mut Self, index, cx| {
                pick(this, index);
                cx.notify();
                // The window is needed to show the new preview.
                let dialog = cx.entity().downgrade();
                let Ok(Some(control)) = this.owner.read_with(cx, |app, _| app.control) else {
                    return;
                };
                cx.defer(move |cx| {
                    control
                        .update(cx, |_, window, cx| {
                            dialog.update(cx, |this, cx| this.refresh(window, cx)).ok();
                        })
                        .ok();
                });
            },
        ))
    }

    fn controls(&self, cx: &mut Context<Self>) -> gpui::Div {
        let row = div().flex().flex_wrap().items_end().gap_3();
        match self.kind {
            ImageChange::Resize => row
                .child(self.choice(
                    0,
                    "Size",
                    ["Percent", "Set width", "Set height", "Exact size"].map(Into::into).into(),
                    self.size_by,
                    |this, index| this.size_by = index,
                    cx,
                ))
                .child(self.number_input(
                    0,
                    ["Percent", "Width in pixels", "Height in pixels", "Width in pixels"]
                        [self.size_by.min(3)],
                    cx,
                ))
                .when(self.size_by == 3, |row| {
                    row.child(self.number_input(1, "Height in pixels", cx))
                }),
            ImageChange::Convert => row
                .child(self.choice(
                    1,
                    "Format",
                    FORMATS.map(Into::into).into(),
                    self.format,
                    |this, index| this.format = index,
                    cx,
                ))
                .when(matches!(self.format, 1 | 2), |row| {
                    row.child(self.number_input(0, "Quality (1–100)", cx))
                }),
            ImageChange::Split => row
                .child(self.number_input(0, "Columns", cx))
                .child(self.number_input(1, "Rows", cx)),
            ImageChange::Watermark => self.watermark_controls(row, cx),
        }
    }

    fn watermark_controls(&self, row: gpui::Div, cx: &mut Context<Self>) -> gpui::Div {
        let mark = &self.watermark;
        let percent = |value: &u8| format!("{value} %").into();
        let at = |all: &[u8], value: u8| all.iter().position(|size| *size == value).unwrap_or(2);
        let choices = row
            .child(self.choice(
                2,
                "Watermark",
                ["Text", "Picture"].map(Into::into).into(),
                usize::from(mark.use_picture),
                |this, index| this.watermark.use_picture = index == 1,
                cx,
            ))
            .child(self.choice(
                3,
                "Place",
                WatermarkPlace::ALL.map(|place| place.label().into()).into(),
                WatermarkPlace::ALL.iter().position(|place| *place == mark.place).unwrap_or(0),
                |this, index| this.watermark.place = WatermarkPlace::ALL[index],
                cx,
            ))
            .child(self.choice(
                4,
                "Height",
                Watermark::SIZES.iter().map(percent).collect(),
                at(&Watermark::SIZES, mark.size),
                |this, index| this.watermark.size = Watermark::SIZES[index],
                cx,
            ))
            .child(self.choice(
                5,
                "Opacity",
                Watermark::OPACITIES.iter().map(percent).collect(),
                at(&Watermark::OPACITIES, mark.opacity),
                |this, index| this.watermark.opacity = Watermark::OPACITIES[index],
                cx,
            ))
            .when(!mark.use_picture, |row| {
                row.child(self.choice(
                    6,
                    "Color",
                    WatermarkColor::ALL.map(|color| color.label().into()).into(),
                    WatermarkColor::ALL.iter().position(|color| *color == mark.color).unwrap_or(0),
                    |this, index| this.watermark.color = WatermarkColor::ALL[index],
                    cx,
                ))
            });
        let source = if mark.use_picture {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("watermark-picture")
                        .outline()
                        .small()
                        .label(tr("Choose picture…"))
                        .on_click(cx.listener(|this, _, window, cx| this.choose_picture(window, cx))),
                )
                .child(
                    plain_hint(cx, mark.picture.clone()).flex_1().min_w_0().text_xs().text_ellipsis(),
                )
        } else {
            div().child(
                Input::new(&self.text).id("watermark-text").aria_label(tr("Text of the watermark")),
            )
        };
        div().flex().flex_col().gap_3().child(source).child(choices)
    }

    /// What comes out, for the first image.
    fn facts(&self, recipe: &Recipe) -> String {
        let [width, height] = self.sources[0].size;
        let result = match recipe {
            Recipe::Resize(size) => match size.of([width, height]) {
                Ok([to_width, to_height]) => {
                    format!("{width} × {height} → {to_width} × {to_height}")
                }
                Err(error) => error.to_string(),
            },
            Recipe::Split(columns, rows) => format!("{} new images", columns * rows),
            Recipe::Convert(CaptureFormatPolicy::Jpeg { .. }) => {
                "Transparent parts become white.".into()
            }
            _ => String::new(),
        };
        let count = self.sources.len();
        match (count, result.is_empty()) {
            (1, _) => result,
            (_, true) => format!("{count} images"),
            (_, false) => format!("{count} images · {result}"),
        }
    }
}

fn fonts(cx: &App) -> Fonts {
    cx.try_global::<crate::caption::CaptionFonts>().map(|fonts| fonts.0.clone())
}

fn preview_frame(cx: &App) -> gpui::Div {
    let colors = cx.theme().colors;
    div()
        .h(px(PICTURE[1] as f32))
        .rounded(px(theme::current(cx).radius))
        .bg(colors.background)
        .border_1()
        .border_color(colors.border)
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
}

fn preview_picture(picture: &Arc<gpui::RenderImage>) -> gpui::Img {
    img(picture.clone()).size_full().object_fit(gpui::ObjectFit::Contain)
}

impl Render for ChangeDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.owner.read_with(cx, |app, _| app.image_input_busy()).unwrap_or(true);
        let recipe = self.recipe(cx);
        let (note, ready) = match &recipe {
            Ok(recipe) => (self.facts(recipe), true),
            Err(problem) => (problem.clone(), false),
        };
        let failed = self
            .failed
            .as_ref()
            .filter(|(tried, _)| recipe.as_ref().is_ok_and(|recipe| recipe == tried))
            .map(|(_, error)| error.clone());
        let preview = self.has_preview().then(|| {
            preview_frame(cx).map(|view| match (&failed, &self.shown) {
                (Some(error), _) => view.child(hint(cx, error.clone())),
                (None, Some((_, picture))) => view.child(preview_picture(picture)),
                _ if self.failed.is_some() => view.child(hint(cx, "No preview")),
                _ => view.child(hint(cx, "Reading…")),
            })
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(preview)
            .child(self.controls(cx))
            .when(!note.is_empty(), |view| view.child(hint(cx, note)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        hint(cx, "Originals stay unchanged. New images go to the save folder.")
                            .flex_1()
                            .min_w_0()
                            .text_xs(),
                    )
                    .child(
                        Button::new("image-change-save")
                            .primary()
                            .label(tr(if self.sources.len() == 1 && self.kind != ImageChange::Split {
                                "Save as new image"
                            } else {
                                "Save new images"
                            }))
                            .disabled(busy || !ready || failed.is_some())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let Ok(recipe) = this.recipe(cx) else {
                                    return;
                                };
                                let sources = this.sources.clone();
                                this.owner
                                    .update(cx, |app, cx| app.change_images(recipe, sources, cx))
                                    .ok();
                                window.close_dialog(cx);
                            })),
                    ),
            )
    }
}

/// An image that was made here instead of captured.
pub(super) fn made_image(pixels: Arc<image::RgbaImage>, path: PathBuf) -> CapturedImage {
    CapturedImage {
        display_id: String::new(),
        window_id: None,
        width: pixels.width(),
        height: pixels.height(),
        png_path: path,
        pixels,
        elapsed_ms: 0,
        source_format: app_core::PixelFormat::Rgba8UnormSrgb,
        display_geometry: None,
        desktop_layout: None,
    }
}

/// The two images and what is different between them.
struct CompareDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    paths: [PathBuf; 2],
    views: Option<[Arc<gpui::RenderImage>; 3]>,
    facts: String,
    shown: usize,
}

fn compare(paths: &[PathBuf; 2]) -> anyhow::Result<([[u32; 2]; 2], app_core::ImageComparison, [image::RgbaImage; 2])> {
    let small = |image: &image::RgbaImage| {
        let [width, height] = fit_inside([image.width(), image.height()], PICTURE);
        image::imageops::thumbnail(image, width, height)
    };
    let first = app_core::load_editor_image(&paths[0])?;
    let left = app_core::MAX_CAPTURE_BYTES - first.as_raw().len() as u64;
    let second = app_core::load_editor_image_with_limit(&paths[1], left)?;
    let sizes = [&first, &second].map(|image| [image.width(), image.height()]);
    let views = [small(&first), small(&second)];
    Ok((sizes, app_core::compare_images(first, &second, || false)?, views))
}

fn compare_facts([first, second]: [[u32; 2]; 2], changed: u64, total: u64) -> String {
    let mut facts = match changed {
        0 => "No visible difference".to_owned(),
        _ => {
            let percent = changed as f64 / total.max(1) as f64 * 100.;
            if percent < 0.01 {
                "Less than 0.01 % is different".into()
            } else {
                format!("{percent:.2} % is different")
            }
        }
    };
    if first != second {
        let [a, b] = [first, second].map(|[width, height]| format!("{width} × {height}"));
        facts.push_str(&format!(" · Different sizes: {a} and {b}"));
    }
    facts
}

impl Render for CompareDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.owner.read_with(cx, |app, _| app.image_input_busy()).unwrap_or(true);
        let run = |copy: bool| {
            move |this: &mut Self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                let paths = this.paths.clone();
                let work = move || {
                    compare(&paths)
                        .map(|(_, comparison, _)| Arc::new(comparison.picture))
                        .map_err(|error| format!("{error:#}"))
                };
                this.owner
                    .update(cx, |app, cx| {
                        app.output_made("differences", "Differences", copy, work, cx)
                    })
                    .ok();
                window.close_dialog(cx);
            }
        };
        let names = [
            ("compare-first", "First image"),
            ("compare-second", "Second image"),
            ("compare-changes", "Differences"),
        ];
        let shown = self.shown;
        let views = names.into_iter().enumerate().map(|(index, (id, label))| {
            quiet_button(
                cx,
                id,
                label,
                self.views.is_none(),
                index == shown,
                cx.listener(move |this, _, _, cx| {
                    this.shown = index;
                    cx.notify();
                }),
            )
        });
        let views = div().flex().gap_1().children(views.collect::<Vec<_>>());
        let ready = self.views.is_some() && !busy;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(views)
            .child(preview_frame(cx).map(|view| match &self.views {
                Some(views) => view.child(preview_picture(&views[shown])),
                None => view.child(hint(cx, self.facts.clone())),
            }))
            .when(self.views.is_some(), |view| {
                view.child(
                    hint(cx, self.facts.clone())
                        .id("compare-facts")
                        .test_support()
                        .aria_label(tr(self.facts.clone())),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        hint(cx, "Red marks what is different. Tiny differences from compression are left out.")
                            .flex_1()
                            .min_w_0()
                            .text_xs(),
                    )
                    .child(
                        Button::new("compare-copy")
                            .label(tr("Copy"))
                            .disabled(!ready)
                            .on_click(cx.listener(run(true))),
                    )
                    .child(
                        Button::new("compare-save")
                            .primary()
                            .label(tr("Save as new image"))
                            .disabled(!ready)
                            .on_click(cx.listener(run(false))),
                    ),
            )
    }
}

impl CaptureWorkspace {
    /// The ticked images in the order they were ticked; nothing when one of them is a recording.
    pub(super) fn chosen_images(&self) -> Option<Vec<&app_core::HistoryEntry>> {
        let entries: Option<Vec<_>> = self
            .history_selected
            .iter()
            .map(|id| self.history_entries.iter().find(|entry| entry.id == *id))
            .collect();
        entries.filter(|entries| {
            !entries.is_empty() && !entries.iter().any(|entry| entry.is_recording())
        })
    }

    pub(crate) fn change_history_image(
        &mut self,
        id: i64,
        kind: ImageChange,
        cx: &mut Context<Self>,
    ) {
        let entry = self.history_entries.iter().find(|entry| entry.id == id);
        if let Some(source) = entry.map(ChangeSource::file) {
            self.open_change_dialog(kind, vec![source], cx);
        }
    }

    /// The capture of this session, saved or not.
    pub(super) fn change_latest(&mut self, kind: ImageChange, cx: &mut Context<Self>) {
        let source = match (&self.last_capture, &self.last_saved) {
            (Some(shot), _) => Some(ChangeSource::pixels(shot)),
            (None, Some(path)) => {
                let entry = self.history_entries.iter().find(|entry| entry.path == *path);
                entry.map(ChangeSource::file)
            }
            (None, None) => None,
        };
        if let Some(source) = source {
            self.open_change_dialog(kind, vec![source], cx);
        }
    }

    pub(super) fn change_chosen_images(
        &mut self,
        kind: ImageChange,
        revision: u64,
        cx: &mut Context<Self>,
    ) {
        if self.history_revision != revision || self.history_loading {
            return;
        }
        let sources = self
            .chosen_images()
            .map(|entries| entries.into_iter().map(ChangeSource::file).collect::<Vec<_>>());
        if let Some(sources) = sources {
            self.open_change_dialog(kind, sources, cx);
        }
    }

    pub(super) fn open_change_dialog(
        &mut self,
        kind: ImageChange,
        sources: Vec<ChangeSource>,
        cx: &mut Context<Self>,
    ) {
        let Some(control) = self.control.filter(|_| !sources.is_empty()) else {
            return;
        };
        let owner = cx.entity();
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    let content = cx.new(|cx| {
                        let mut dialog = ChangeDialog::new(&owner, kind, sources, window, cx);
                        dialog.refresh(window, cx);
                        dialog
                    });
                    let input = match kind {
                        ImageChange::Watermark => content.read(cx).text.clone(),
                        _ => content.read(cx).numbers[0].clone(),
                    };
                    window.open_dialog(cx, move |dialog, _, _| {
                        let shown = content.clone();
                        dialog
                            .title(tr(kind.title()))
                            .w(px(PICTURE[0] as f32 + 80.))
                            .on_close(move |_, window, cx| {
                                if let Some((_, picture)) =
                                    shown.update(cx, |content, _| content.shown.take())
                                {
                                    window.drop_image(picture).ok();
                                }
                            })
                            .child(content.clone())
                    });
                    input.update(cx, |input, cx| input.focus(window, cx));
                })
                .ok();
        });
    }

    /// Every image gets its new files; one that fails does not stop the others.
    fn change_images(
        &mut self,
        recipe: Recipe,
        sources: Vec<ChangeSource>,
        cx: &mut Context<Self>,
    ) {
        let (Some(folder), Some(database)) =
            (self.output_directory.clone(), self.history_database.clone())
        else {
            return;
        };
        if self.image_input_busy() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.saving = true;
        self.history_export_cancel = Some(cancel.clone());
        self.save_status = "Making new images…".into();
        let revision = self.history_revision;
        let work = ChangeWork {
            recipe: recipe.clone(),
            sources,
            fonts: fonts(cx),
            database,
            format_catalog: self.format_catalog.clone(),
            naming: self.naming(),
            folder,
            cancel,
        };
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { work.run() }).await;
            this.update(cx, |this, cx| {
                use crate::ui::Notification;
                let (status, made, failed) = match result {
                    Ok(report) => (report.status(), report.made, !report.failures.is_empty()),
                    Err(error) => (format!("No new image was made. {error}"), 0, true),
                };
                let note = if failed { Notification::error } else { Notification::success };
                this.show_notification(note(tr(status.clone())), cx);
                this.finish_history_export(status, revision, cx);
                if made > 0 && this.history_visible {
                    this.refresh_history(None, cx);
                }
            })
            .ok();
        })
        .detach();
        if let Recipe::Watermark(mark) = recipe {
            self.change_preferences(|preferences| preferences.watermark = mark, cx);
        }
        cx.notify();
    }

    pub(super) fn compare_chosen_images(&mut self, revision: u64, cx: &mut Context<Self>) {
        if self.history_revision != revision || self.history_loading {
            return;
        }
        let paths = self
            .chosen_images()
            .map(|entries| entries.iter().map(|entry| entry.path.clone()).collect::<Vec<_>>());
        let Some((control, paths)) =
            self.control.zip(paths.and_then(|paths| <[PathBuf; 2]>::try_from(paths).ok()))
        else {
            return;
        };
        let owner = cx.entity();
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    let read = paths.clone();
                    let content = cx.new(|_| CompareDialog {
                        owner: owner.downgrade(),
                        paths,
                        views: None,
                        facts: "Comparing…".into(),
                        shown: 2,
                    });
                    content.update(cx, |_, cx| {
                        cx.observe(&owner, |_, _, cx| cx.notify()).detach();
                        cx.spawn(async move |this, cx| {
                            let result = cx
                                .background_spawn(async move {
                                    let (sizes, result, [first, second]) = compare(&read)?;
                                    let picture = &result.picture;
                                    let [width, height] =
                                        fit_inside([picture.width(), picture.height()], PICTURE);
                                    let picture =
                                        image::imageops::thumbnail(picture, width, height);
                                    let facts = compare_facts(sizes, result.changed, result.total);
                                    let views = [first, second, picture].map(thumbnail_render_image);
                                    anyhow::Ok((views, facts))
                                })
                                .await;
                            this.update(cx, |this, cx| {
                                match result {
                                    Ok((views, facts)) => {
                                        this.views = Some(views);
                                        this.facts = facts;
                                    }
                                    Err(error) => this.facts = format!("Not compared: {error:#}"),
                                }
                                cx.notify();
                            })
                            .ok();
                        })
                        .detach();
                    });
                    window.open_dialog(cx, move |dialog, _, _| {
                        let shown = content.clone();
                        dialog
                            .title(tr("Compare two images"))
                            .w(px(PICTURE[0] as f32 + 80.))
                            .on_close(move |_, window, cx| {
                                let views = shown.update(cx, |content, _| content.views.take());
                                for picture in views.into_iter().flatten() {
                                    window.drop_image(picture).ok();
                                }
                            })
                            .child(content.clone())
                    });
                })
                .ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test::TestWindowExt as _;
    use gpui::TestAppContext;

    #[gpui::test]
    fn chosen_images_become_new_files_and_the_originals_stay(cx: &mut TestAppContext) {
        let root = std::env::temp_dir().join(format!("shotlet-change-{}", app_core::cuid2(24)));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let clear = image::Rgba([0, 0, 0, 0]);
        let solid = image::Rgba([20, 40, 60, 255]);
        let pictures = [
            image::RgbaImage::from_fn(40, 20, |x, _| if x < 20 { clear } else { solid }),
            image::RgbaImage::from_pixel(40, 20, solid),
        ];
        let paths = ["first.png", "second.png"].map(|name| root.join(name));
        let database = root.join("history.sqlite3");
        for (picture, path) in pictures.iter().zip(&paths) {
            picture.save(path).unwrap();
            app_core::record_saved_capture(&database, path).unwrap();
        }
        let originals = paths.clone().map(|path| std::fs::read(path).unwrap());
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                this.format_catalog = format_catalog::FormatCatalog::at(root.join("formats.json"));
                this.output_directory = Some(root.clone());
                this.history_database = Some(database.clone());
                this.show_page(ControlPage::History, cx);
                this.restart_history(cx);
            })
            .unwrap();
        cx.run_until_parked();
        let choose = |this: &mut CaptureWorkspace| {
            let mut entries: Vec<_> = this.history_entries.iter().collect();
            entries.sort_by_key(|entry| entry.path.clone());
            this.history_selected = entries
                .iter()
                .filter(|entry| paths.contains(&entry.path))
                .map(|entry| entry.id)
                .collect();
            assert_eq!(this.history_selected.len(), 2);
            this.history_revision
        };
        // The way of a person: dialog, format, button.
        handle
            .update(cx, |this, _, cx| {
                let revision = choose(this);
                this.change_chosen_images(ImageChange::Convert, revision, cx);
            })
            .unwrap();
        cx.run_until_parked();
        let jpeg = |window: &mut Window, cx: &mut App| {
            window.render_frame(cx);
            window.click(("image-change", 1_usize), cx);
            crate::ui_tests::click_label("JPEG", window, cx);
            window.render_frame(cx);
            assert!(window.try_find("image-change-first").is_some(), "JPEG has a quality");
            window.click("image-change-save", cx);
        };
        cx.update_window(handle.into(), |_, window, cx| jpeg(window, cx)).unwrap();
        cx.run_until_parked();
        let status = handle.update(cx, |this, _, _| this.save_status.clone()).unwrap();
        assert_eq!(status, "2 new images saved. Originals are kept.");
        let flat = image::open(root.join("first.jpg")).unwrap().to_rgb8();
        assert!(flat.get_pixel(2, 10).0.iter().all(|part| *part > 245), "white, not black");
        assert!(root.join("second.jpg").is_file());

        let mark = Watermark {
            use_picture: true,
            picture: paths[1].to_string_lossy().into_owned(),
            opacity: 100,
            ..Default::default()
        };
        for recipe in [
            Recipe::Resize(ImageSize::Percent(200)),
            Recipe::Split(2, 1),
            Recipe::Watermark(mark.clone()),
        ] {
            handle
                .update(cx, |this, _, cx| {
                    assert!(!this.image_input_busy());
                    choose(this);
                    let chosen = this.chosen_images().unwrap();
                    let sources = chosen.into_iter().map(ChangeSource::file).collect();
                    this.change_images(recipe, sources, cx);
                    assert!(this.saving && this.history_export_cancel.is_some());
                })
                .unwrap();
            cx.run_until_parked();
        }
        let size = |name: &str| image::image_dimensions(root.join(name)).unwrap();
        assert_eq!(size("first 80x40.png"), (80, 40));
        assert_eq!(size("second part 02.png"), (20, 20));
        assert_eq!(size("first watermark.png"), (40, 20));
        handle
            .update(cx, |this, _, _| {
                assert_eq!(this.history_entries.len(), 2 + 2 + 2 + 4 + 2);
                assert_eq!(this.preferences.watermark, mark, "remembered");
            })
            .unwrap();
        for (path, before) in paths.iter().zip(&originals) {
            assert_eq!(&std::fs::read(path).unwrap(), before);
        }

        handle
            .update(cx, |this, _, cx| {
                let revision = choose(this);
                this.compare_chosen_images(revision, cx);
            })
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.find("compare-facts");
            window.find_by_label("50.00 % is different");
            window.click("compare-first", cx);
            window.render_frame(cx);
            window.click("compare-save", cx);
        })
        .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                let saved = this.last_saved.as_ref().expect("the differences are the latest image");
                assert_eq!(image::image_dimensions(saved).unwrap(), (40, 20));
            })
            .unwrap();
        // Windows can still hold the database for a moment.
        std::fs::remove_dir_all(root).ok();
    }

    #[test]
    fn a_report_names_what_failed() {
        let mut report = ChangeReport { made: 1, ..Default::default() };
        assert_eq!(report.status(), "1 new image saved. The original is kept.");
        report.failures = (0..5).map(|index| format!("{index}: no")).collect();
        assert_eq!(report.status().lines().count(), 5);
        report.canceled = true;
        assert!(report.status().starts_with("Canceled · 1 new image"));
        assert_eq!(compare_facts([[4, 4]; 2], 0, 16), "No visible difference");
        assert!(compare_facts([[4, 4], [5, 4]], 1, 100_000).contains("4 × 4 and 5 × 4"));
    }
}
