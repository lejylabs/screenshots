//! Background, space, corners, shadow, border and look of an image. The same choices serve the
//! dialog for one image and, when wanted, every new screenshot.
use super::*;
use app_core::{ImageStyle, StyleAmount, StyleBackground, StyleBorder, StyleLook};
use crate::ui::WindowExt as _;

const PICTURE: [u32; 2] = [560, 300];

/// Where the image of the dialog comes from.
#[derive(Clone)]
pub(crate) enum StyleSource {
    File(PathBuf),
    Pixels(Arc<image::RgbaImage>),
}

impl StyleSource {
    pub(super) fn load(self) -> Result<Arc<image::RgbaImage>, String> {
        match self {
            Self::File(path) => app_core::load_saved_image(&path, || false)
                .map(Arc::new)
                .map_err(|error| format!("{error:#}")),
            Self::Pixels(pixels) => Ok(pixels),
        }
    }
}

struct StyleDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    source: StyleSource,
    /// Reduced copy; the preview never needs the full image again.
    small: Option<Arc<image::RgbaImage>>,
    shown: Option<(ImageStyle, Arc<gpui::RenderImage>)>,
    error: Option<String>,
    working: bool,
    _owner_changed: gpui::Subscription,
}

impl StyleDialog {
    /// Prepares the preview for the current choices; changes meanwhile are picked up afterwards.
    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(style) = self.owner.read_with(cx, |app, _| app.preferences.style) else {
            return;
        };
        let current = self.shown.as_ref().is_some_and(|(shown, _)| same_picture(*shown, style));
        if self.working || current || self.error.is_some() {
            return;
        }
        self.working = true;
        let small = self.small.clone();
        let source = self.source.clone();
        cx.spawn_in(window, async move |this, cx| {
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
                    let picture = style.apply(&small).map_err(|error| format!("{error:#}"))?;
                    Ok::<_, String>((small, thumbnail_render_image(picture)))
                })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.working = false;
                match result {
                    Ok((small, picture)) => {
                        this.small = Some(small);
                        if let Some((_, previous)) = this.shown.replace((style, picture)) {
                            window.drop_image(previous).ok();
                        }
                    }
                    Err(error) => this.error = Some(format!("No preview: {error}")),
                }
                this.refresh(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn same_picture(a: ImageStyle, b: ImageStyle) -> bool {
    ImageStyle { automatic: false, ..a } == ImageStyle { automatic: false, ..b }
}

impl Render for StyleDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let controls = self.owner.update(cx, |app, cx| {
            let controls = app.style_controls(StyleOf::Screenshots, cx);
            (controls, app.image_input_busy())
        });
        let Ok((controls, busy)) = controls else {
            return div();
        };
        let run = |copy: bool| {
            move |this: &mut Self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                let source = this.source.clone();
                this.owner.update(cx, |app, cx| app.output_styled(source, copy, cx)).ok();
                window.close_dialog(cx);
            }
        };
        let blocked = busy || self.error.is_some();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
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
                    .map(|view| match (&self.error, &self.shown) {
                        (Some(error), _) => view.child(hint(cx, error.clone())),
                        (None, Some((_, picture))) => view.child(
                            img(picture.clone()).size_full().object_fit(gpui::ObjectFit::Contain),
                        ),
                        _ => view.child(hint(cx, "Reading…")),
                    }),
            )
            .child(controls)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        hint(cx, "The original stays unchanged. Your choices are remembered.")
                            .flex_1()
                            .text_xs(),
                    )
                    .child(
                        Button::new("style-copy")
                            .label(tr("Copy"))
                            .disabled(blocked)
                            .on_click(cx.listener(run(true))),
                    )
                    .child(
                        Button::new("style-save")
                            .primary()
                            .label(tr("Save as new image"))
                            .disabled(blocked)
                            .on_click(cx.listener(run(false))),
                    ),
            )
    }
}

/// Whose background and effects the controls change.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum StyleOf {
    Screenshots,
    /// The extra shortcut at this place.
    #[cfg(target_os = "windows")]
    Shortcut(usize),
}

impl CaptureWorkspace {
    fn style_of(&self, of: StyleOf) -> ImageStyle {
        match of {
            StyleOf::Screenshots => self.preferences.style,
            #[cfg(target_os = "windows")]
            StyleOf::Shortcut(index) => self
                .preferences
                .shortcuts
                .get(index)
                .and_then(|shortcut| shortcut.style)
                .unwrap_or(self.preferences.style),
        }
    }

    fn change_style(
        &mut self,
        of: StyleOf,
        change: impl FnOnce(&mut ImageStyle),
        cx: &mut Context<Self>,
    ) {
        let mut style = self.style_of(of);
        change(&mut style);
        self.change_preferences(
            |preferences| match of {
                StyleOf::Screenshots => preferences.style = style,
                #[cfg(target_os = "windows")]
                StyleOf::Shortcut(index) => {
                    if let Some(shortcut) = preferences.shortcuts.get_mut(index) {
                        shortcut.style = Some(style);
                    }
                }
            },
            cx,
        );
    }

    fn style_menu<T: Copy + PartialEq + 'static, const N: usize>(
        &self,
        of: StyleOf,
        index: usize,
        name: &'static str,
        all: [T; N],
        label: fn(T) -> &'static str,
        current: T,
        set: fn(&mut ImageStyle, T),
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(hint(cx, name).text_xs())
            .child(choice_menu(
                cx,
                ("image-style", index),
                name.into(),
                all.iter().map(|choice| label(*choice).into()).collect(),
                all.iter().position(|choice| *choice == current).unwrap_or(0),
                self.settings_loading || self.settings_saving,
                move |this, index, cx| {
                    if let Some(choice) = all.get(index).copied() {
                        this.change_style(of, |style| set(style, choice), cx);
                    }
                },
            ))
    }

    pub(super) fn style_controls(&self, of: StyleOf, cx: &mut Context<Self>) -> gpui::Div {
        let style = self.style_of(of);
        let (amounts, amount) = (StyleAmount::ALL, StyleAmount::label as fn(_) -> _);
        div()
            .flex()
            .flex_wrap()
            .gap_3()
            .child(self.style_menu(
                of,
                0,
                "Background",
                StyleBackground::ALL,
                StyleBackground::label,
                style.background,
                |style, choice| style.background = choice,
                cx,
            ))
            .child(self.style_menu(of, 1, "Space", amounts, amount, style.space, |style, choice| style.space = choice, cx))
            .child(self.style_menu(of, 2, "Round corners", amounts, amount, style.corners, |style, choice| style.corners = choice, cx))
            .child(self.style_menu(of, 3, "Shadow", amounts, amount, style.shadow, |style, choice| style.shadow = choice, cx))
            .child(self.style_menu(of, 4, "Border", amounts, amount, style.border, |style, choice| style.border = choice, cx))
            .child(self.style_menu(
                of,
                5,
                "Border color",
                StyleBorder::ALL,
                StyleBorder::label,
                style.border_color,
                |style, choice| style.border_color = choice,
                cx,
            ))
            .child(self.style_menu(
                of,
                6,
                "Look",
                StyleLook::ALL,
                StyleLook::label,
                style.look,
                |style, choice| style.look = choice,
                cx,
            ))
    }

    pub(crate) fn open_style_dialog(&mut self, source: StyleSource, cx: &mut Context<Self>) {
        let Some(control) = self.control else {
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
                        let mut dialog = StyleDialog {
                            owner: owner.downgrade(),
                            source,
                            small: None,
                            shown: None,
                            error: None,
                            working: false,
                            _owner_changed: cx.observe_in(&owner, window, |this: &mut StyleDialog, _, window, cx| {
                                this.refresh(window, cx);
                                cx.notify();
                            }),
                        };
                        dialog.refresh(window, cx);
                        dialog
                    });
                    window.open_dialog(cx, move |dialog, _, _| {
                        let shown = content.clone();
                        dialog
                            .title(tr("Background and effects"))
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
                })
                .ok();
        });
    }

    /// The result becomes the latest image; it never uploads on its own.
    fn output_styled(&mut self, source: StyleSource, copy: bool, cx: &mut Context<Self>) {
        let style = self.preferences.style;
        let work = move || {
            let pixels = source.load()?;
            style.apply(&pixels).map(Arc::new).map_err(|error| format!("{error:#}"))
        };
        self.output_made("styled", "Background and effects", copy, work, cx);
    }

    /// Copies or saves an image that is made here instead of captured.
    pub(super) fn output_made(
        &mut self,
        prefix: &'static str,
        title: &'static str,
        copy: bool,
        work: impl FnOnce() -> Result<Arc<image::RgbaImage>, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.output_directory.clone().filter(|_| !self.image_input_busy())
        else {
            return;
        };
        self.capture_origin = CaptureOrigin::Unknown;
        self.begin_capturing(cx);
        self.capture_status = "Preparing the new image…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let pixels = work()?;
                    let name = format!("{prefix}-{}.png", app_core::cuid2(24));
                    let shot = image_change::made_image(pixels, folder.join(name));
                    let render = render_thumbnail(&shot);
                    Ok::<_, String>((shot, render))
                })
                .await;
            this.update(cx, |this, cx| {
                this.finish_capturing(cx);
                if this.quitting {
                    this.finish_quit_if_idle(cx);
                    return;
                }
                match result {
                    Ok((shot, render)) => {
                        this.history_focus = None;
                        this.replace_last_render(render, cx);
                        this.last_saved = None;
                        this.last_capture = Some(shot.clone());
                        this.capture_status = "New image prepared. Originals are kept.".into();
                        if copy {
                            this.save_status = "Not saved · Image is kept in memory".into();
                            this.expire_last_capture(cx);
                        } else {
                            this.clipboard_status = "Clipboard unchanged (Save only)".into();
                        }
                        this.output_captures(if copy { Vec::new() } else { vec![shot] }, copy, cx);
                    }
                    Err(error) => {
                        this.capture_status = format!("{title} failed: {error}");
                        this.show_notification(
                            crate::ui::Notification::error(tr(error)).title(tr(title)),
                            cx,
                        );
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}
