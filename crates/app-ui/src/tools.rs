//! Read something from the screen or an image: text, QR code, color, size, file hash.
//! Results go to the clipboard because the user asked for exactly that; images stay unchanged.
use super::*;
use std::{path::Path, sync::OnceLock};

/// Implementations owned by the desktop crate; all run on background threads.
#[derive(Clone, Copy)]
pub struct ImageTools {
    /// Takes the picture and a language tag; an empty tag follows the system.
    pub text: fn(image::RgbaImage, &str) -> anyhow::Result<String>,
    /// Installed recognition languages as tag and name; empty where they cannot be listed.
    pub text_languages: fn() -> anyhow::Result<Vec<(String, String)>>,
    pub qr: fn(image::RgbaImage) -> anyhow::Result<String>,
    /// Makes a QR code from 1–2048 bytes of text.
    pub qr_code: fn(&str) -> anyhow::Result<image::RgbaImage>,
    pub sha256: fn(&Path) -> anyhow::Result<String>,
    /// Takes `status`, `enable` or `disable`; answers `enabled`, `disabled`, `conflict` or `blocked`.
    pub autostart: fn(&str) -> anyhow::Result<&'static str>,
    /// Takes `status`, `enable` or `disable` and the text of the entry; answers like `autostart`.
    #[cfg(target_os = "windows")]
    pub explorer_menu: fn(&str, &str) -> anyhow::Result<&'static str>,
    /// Submits a system notification with title and text.
    pub notify: fn(&str, &str) -> anyhow::Result<()>,
}

static TOOLS: OnceLock<ImageTools> = OnceLock::new();

pub fn install_image_tools(tools: ImageTools) -> anyhow::Result<()> {
    TOOLS
        .set(tools)
        .map_err(|_| anyhow::anyhow!("Image tools are already installed"))
}

/// How a screenshot is saved in this format; the quality matters only for JPEG.
pub(crate) fn format_policy(
    format: app_core::ImageExportFormat,
    quality: u8,
) -> app_core::CaptureFormatPolicy {
    use app_core::{CaptureFormatPolicy as Policy, ImageExportFormat as Format};
    match format {
        Format::Png => Policy::Png,
        Format::Jpeg => Policy::Jpeg {
            quality: app_core::CaptureImageQuality::new(quality.clamp(1, 100))
                .expect("the quality was just limited"),
        },
        Format::WebP => Policy::WebpLossless,
    }
}

pub(crate) fn installed() -> bool {
    TOOLS.get().is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScreenTool {
    Text,
    Qr,
    Color,
    Measure,
    /// Keeps the area on the desktop instead of reading it.
    Pin,
    /// Any number of areas on all displays as one image.
    #[cfg(target_os = "windows")]
    Areas,
    #[cfg(target_os = "windows")]
    Scroll,
    #[cfg(target_os = "windows")]
    Video,
    #[cfg(target_os = "windows")]
    Gif,
    /// One screenshot of the area after the other.
    #[cfg(target_os = "windows")]
    Series,
}

impl ScreenTool {
    /// The result is a screenshot like any other, so the choices for screenshots apply.
    pub(crate) fn takes_screenshot(self) -> bool {
        #[cfg(target_os = "windows")]
        return self == Self::Areas;
        #[cfg(not(target_os = "windows"))]
        false
    }

    fn result_name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Qr => "QR code content",
            Self::Color => "Color",
            Self::Measure => "Size",
            Self::Pin => "Pinned image",
            #[cfg(target_os = "windows")]
            Self::Areas => "Selection",
            #[cfg(target_os = "windows")]
            Self::Scroll => "Scrolling capture",
            #[cfg(target_os = "windows")]
            Self::Video | Self::Gif => "Recording",
            #[cfg(target_os = "windows")]
            Self::Series => "Series of screenshots",
        }
    }

    pub(crate) fn instruction(
        self,
        source: Option<&CapturedImage>,
        at: Option<[f32; 2]>,
        format: app_core::ColorFormat,
    ) -> gpui::SharedString {
        match self {
            Self::Text => "Drag over the text to copy · Esc cancels".into(),
            Self::Qr => "Drag around the QR code · Esc cancels".into(),
            Self::Measure => "Drag to measure in pixels · Esc cancels".into(),
            Self::Pin => "Drag an area or click a window to pin it · Esc cancels".into(),
            // The areas come with their own help.
            #[cfg(target_os = "windows")]
            Self::Areas => "".into(),
            #[cfg(target_os = "windows")]
            Self::Scroll => {
                "Drag over the part that scrolls. Move the mouse later to stop · Esc cancels".into()
            }
            #[cfg(target_os = "windows")]
            Self::Video => "Drag an area or click a window to record a video · Esc cancels".into(),
            #[cfg(target_os = "windows")]
            Self::Gif => "Drag an area or click a window to record a GIF · Esc cancels".into(),
            #[cfg(target_os = "windows")]
            Self::Series => {
                "Drag an area or click a window for a series of screenshots · Esc cancels".into()
            }
            Self::Color => source
                .zip(at)
                .and_then(|(source, at)| color_at(source, at, format))
                .map_or("Click to copy a color · Esc cancels".into(), |color| {
                    format!("{color} · Click to copy · F changes the format · Esc cancels").into()
                }),
        }
    }
}

fn color_at(
    source: &CapturedImage,
    [x, y]: [f32; 2],
    format: app_core::ColorFormat,
) -> Option<String> {
    if x < 0. || y < 0. {
        return None;
    }
    let [r, g, b, _] = source.pixels.get_pixel_checked(x as u32, y as u32)?.0;
    Some(format.write([r, g, b]))
}

fn read(tool: ScreenTool, pixels: image::RgbaImage, language: &str) -> Result<String, String> {
    let tools = TOOLS.get().ok_or("This tool is not available here.")?;
    match tool {
        ScreenTool::Text => (tools.text)(pixels, language),
        ScreenTool::Qr => (tools.qr)(pixels),
        _ => unreachable!("answered without reading"),
    }
    .map_err(|error| format!("{error:#}"))
}

pub(crate) fn qr_code(text: &str) -> Result<image::RgbaImage, String> {
    let tools = TOOLS.get().ok_or("This tool is not available here.")?;
    (tools.qr_code)(text).map_err(|error| format!("{error:#}"))
}

pub(crate) fn notify(title: &'static str, body: String, cx: &App) {
    if let Some(tools) = TOOLS.get().copied() {
        cx.background_spawn(async move {
            let (title, body) = (language::tr_text(title), language::tr_text(&body));
            if let Err(error) = (tools.notify)(&title, &body) {
                tracing::warn!(%error, "notification not shown");
            }
        })
        .detach();
    }
}

impl CaptureWorkspace {
    pub(super) fn start_screen_tool(&mut self, tool: ScreenTool, cx: &mut Context<Self>) {
        // The same command, shortcut or tray entry ends a running recording.
        #[cfg(target_os = "windows")]
        if matches!(tool, ScreenTool::Video | ScreenTool::Gif) && self.recording() {
            self.end_recording();
            return;
        }
        #[cfg(target_os = "windows")]
        if tool == ScreenTool::Series && self.end_series(cx) {
            return;
        }
        if self.capture_input_busy() || self.tool_busy || self.capture_waits_for_output(cx) {
            return;
        }
        self.edit_selection = false;
        self.screen_tool = Some(tool);
        self.open_overlays(OverlayMode::Fullscreen, cx);
        // From the tray the graphics start first and the overlay follows on its own.
        if !self.capturing && !self.switching_graphics {
            self.screen_tool = None;
        }
    }

    pub(super) fn run_screen_tool(
        &mut self,
        tool: ScreenTool,
        source: CapturedImage,
        region: app_core::PixelRegion,
        at: [f32; 2],
        format: app_core::ColorFormat,
        cx: &mut Context<Self>,
    ) {
        if self.capturing || self.output_blocks_capture() || self.quitting || self.tool_busy {
            return;
        }
        if tool == ScreenTool::Pin {
            self.pin_region(source, region, cx);
            return;
        }
        #[cfg(target_os = "windows")]
        match tool {
            ScreenTool::Scroll => return self.capture_scrolling(source, region, cx),
            ScreenTool::Series => return self.start_series(source, region, cx),
            ScreenTool::Video => {
                return self.start_recording(source, region, app_core::RecordingFormat::Video, cx);
            }
            ScreenTool::Gif => {
                return self.start_recording(source, region, app_core::RecordingFormat::Gif, cx);
            }
            _ => {}
        }
        self.close_overlays(cx);
        let language = self.preferences.text_language.clone();
        match tool {
            ScreenTool::Color => {
                let color = color_at(&source, at, format).ok_or("No pixel at this position.".into());
                self.change_preferences(|preferences| preferences.color_format = format, cx);
                self.finish_tool(tool.result_name(), color, cx);
            }
            ScreenTool::Measure => self.finish_tool(
                tool.result_name(),
                Ok(format!("{} × {}", region.width, region.height)),
                cx,
            ),
            ScreenTool::Text | ScreenTool::Qr => self.spawn_tool(
                tool.result_name(),
                move || {
                    let shot = app_core::crop_snapshot(&source, region)
                        .map_err(|error| format!("{error:#}"))?;
                    drop(source);
                    read(tool, Arc::unwrap_or_clone(shot.pixels), &language)
                },
                cx,
            ),
            _ => {}
        }
    }

    pub(super) fn run_image_tool(
        &mut self,
        tool: ScreenTool,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let language = self.preferences.text_language.clone();
        self.spawn_tool(
            tool.result_name(),
            move || {
                let pixels = app_core::load_saved_image(&path, || false)
                    .map_err(|error| format!("{error:#}"))?;
                read(tool, pixels, &language)
            },
            cx,
        );
    }

    /// The same for pixels that are in memory already.
    pub(super) fn read_pixels(
        &mut self,
        tool: ScreenTool,
        pixels: Arc<image::RgbaImage>,
        cx: &mut Context<Self>,
    ) {
        let language = self.preferences.text_language.clone();
        self.spawn_tool(
            tool.result_name(),
            move || read(tool, Arc::unwrap_or_clone(pixels), &language),
            cx,
        );
    }

    pub(super) fn copy_file_hash(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.spawn_tool(
            "SHA-256",
            move || {
                let tools = TOOLS.get().ok_or("This tool is not available here.")?;
                (tools.sha256)(&path).map_err(|error| format!("{error:#}"))
            },
            cx,
        );
    }

    fn spawn_tool(
        &mut self,
        name: &'static str,
        work: impl FnOnce() -> Result<String, String> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.tool_busy || self.quitting {
            return;
        }
        self.tool_busy = true;
        self.capture_status = format!("{name}: reading…");
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { work() }).await;
            this.update(cx, |this, cx| {
                this.tool_busy = false;
                if !this.quitting {
                    this.finish_tool(name, result, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn finish_tool(
        &mut self,
        name: &'static str,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::Notification;
        let note = match result {
            Ok(value) if value.trim().is_empty() => {
                self.capture_status = format!("{name}: nothing found. Clipboard unchanged.");
                Notification::warning(tr(self.capture_status.clone()))
            }
            Ok(value) => {
                let value = value.trim().to_owned();
                let mut preview: String = value.chars().take(80).collect();
                if preview.len() < value.len() {
                    preview.push('…');
                }
                self.capture_status = format!("{name} copied");
                self.clipboard_status = format!("{name} copied to clipboard");
                if name == ScreenTool::Text.result_name() && self.preferences.correct_text {
                    self.show_text(value.clone(), cx);
                }
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value));
                Notification::success(preview).title(tr(self.capture_status.clone()))
            }
            Err(error) => {
                self.capture_status = format!("{name}: {error}");
                Notification::error(tr(error)).title(tr(format!("{name} not copied")))
            }
        };
        if self.control.is_none() {
            // Started from the tray or a shortcut: say it on the desktop.
            notify("Shotlet", self.capture_status.clone(), cx);
        }
        self.show_notification(note, cx);
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    /// Short-lived message in the app window; the status line keeps the same text.
    pub(super) fn show_notification(
        &self,
        note: crate::ui::Notification,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::WindowExt as _;
        let Some(control) = self.control else {
            return;
        };
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| window.push_notification(note, cx))
                .ok();
        });
    }

    /// Asks once, when the settings page shows them.
    pub(super) fn load_text_languages(&mut self, cx: &mut Context<Self>) {
        let Some(tools) = TOOLS.get().copied().filter(|_| self.text_languages.is_none()) else {
            return;
        };
        self.text_languages = Some(Vec::new());
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { (tools.text_languages)() })
                .await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(found) => this.text_languages = Some(found),
                    Err(error) => tracing::warn!(%error, "text languages not listed"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The format of automatic saves lives in its own file, shared with the command line.
    pub(super) fn load_capture_format(&mut self, cx: &mut Context<Self>) {
        if self.capture_format.is_some() {
            return;
        }
        let catalog = self.format_catalog.clone();
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async move { catalog.load() }).await;
            this.update(cx, |this, cx| {
                match found {
                    Ok(settings) => this.capture_format = Some(settings.capture.format()),
                    Err(error) => {
                        this.settings_status = format!("Screenshot format not read: {error:#}");
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn choose_capture_format(
        &mut self,
        format: app_core::ImageExportFormat,
        cx: &mut Context<Self>,
    ) {
        if self.settings_loading || self.settings_saving || self.quitting {
            return;
        }
        let catalog = self.format_catalog.clone();
        let quality = self.jpeg_quality;
        self.settings_saving = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut settings = catalog.load()?;
                    settings.capture = format_policy(format, quality);
                    settings.save_at(&catalog.resolve()?)
                })
                .await;
            this.update(cx, |this, cx| {
                this.settings_saving = false;
                this.settings_status = match result {
                    Ok(()) => {
                        this.capture_format = Some(format);
                        format!("New screenshots are saved as {}", format.label())
                    }
                    Err(error) => format!("Screenshot format unchanged: {error:#}"),
                };
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Entries of versions up to 0.1.0-alpha.3 would open the window at every login.
    #[cfg(target_os = "windows")]
    pub(super) fn migrate_autostart() {
        if let Some(tools) = TOOLS.get()
            && let Err(error) = (tools.autostart)("migrate")
        {
            tracing::warn!(%error, "login entry could not be updated");
        }
    }

    /// Like [`Self::query_autostart`] for "Upload with Shotlet" in the Explorer.
    #[cfg(target_os = "windows")]
    pub(super) fn query_explorer_menu(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let Some(tools) = TOOLS.get().copied() else {
            return;
        };
        if self.explorer_menu_busy || self.quitting {
            return;
        }
        self.explorer_menu_busy = true;
        let label = tr("Upload with Shotlet");
        cx.spawn(async move |this, cx| {
            let result =
                cx.background_spawn(async move { (tools.explorer_menu)(action, &label) }).await;
            this.update(cx, |this, cx| {
                this.explorer_menu_busy = false;
                match result {
                    Ok(state) => this.explorer_menu = Some(state),
                    Err(error) => {
                        this.settings_status = format!("Explorer menu unchanged: {error:#}")
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Reads or changes the login entry; the switch shows only what the system confirmed.
    pub(super) fn query_autostart(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let Some(tools) = TOOLS.get().copied() else {
            return;
        };
        if self.autostart_busy || self.quitting {
            return;
        }
        self.autostart_busy = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { (tools.autostart)(action) })
                .await;
            this.update(cx, |this, cx| {
                this.autostart_busy = false;
                match result {
                    Ok(state) => this.autostart = Some(state),
                    Err(error) => {
                        this.settings_status = format!("Start with the system unchanged: {error:#}")
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picked_color_is_hex_and_stays_inside_the_image() {
        use app_core::ColorFormat::{Hex, Rgb};
        let shot = CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 2,
            height: 1,
            png_path: "fixture.png".into(),
            pixels: Arc::new(image::RgbaImage::from_fn(2, 1, |x, _| {
                image::Rgba([x as u8 * 255, 10, 171, 255])
            })),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        assert_eq!(color_at(&shot, [1.7, 0.2], Hex).as_deref(), Some("#FF0AAB"));
        assert_eq!(color_at(&shot, [1., 0.], Rgb).as_deref(), Some("rgb(255, 10, 171)"));
        assert_eq!(color_at(&shot, [2., 0.], Hex), None);
        assert_eq!(color_at(&shot, [-0.1, 0.], Hex), None);
        assert!(
            ScreenTool::Color
                .instruction(Some(&shot), Some([0., 0.]), Hex)
                .starts_with("#000AAB")
        );
    }
}
