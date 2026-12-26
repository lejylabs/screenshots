//! Read something from the screen or an image: text, QR code, color, size, file hash.
//! Results go to the clipboard because the user asked for exactly that; images stay unchanged.
use super::*;
use std::{path::Path, sync::OnceLock};

/// Implementations owned by the desktop crate; all run on background threads.
#[derive(Clone, Copy)]
pub struct ImageTools {
    pub text: fn(image::RgbaImage) -> anyhow::Result<String>,
    pub qr: fn(image::RgbaImage) -> anyhow::Result<String>,
    pub sha256: fn(&Path) -> anyhow::Result<String>,
    /// Takes `status`, `enable` or `disable`; answers `enabled`, `disabled` or `conflict`.
    pub autostart: fn(&str) -> anyhow::Result<&'static str>,
}

static TOOLS: OnceLock<ImageTools> = OnceLock::new();

pub fn install_image_tools(tools: ImageTools) -> anyhow::Result<()> {
    TOOLS
        .set(tools)
        .map_err(|_| anyhow::anyhow!("Image tools are already installed"))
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
}

impl ScreenTool {
    fn result_name(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Qr => "QR code content",
            Self::Color => "Color",
            Self::Measure => "Size",
        }
    }

    pub(crate) fn instruction(
        self,
        source: Option<&CapturedImage>,
        at: Option<[f32; 2]>,
    ) -> gpui::SharedString {
        match self {
            Self::Text => "Drag over the text to copy · Esc cancels".into(),
            Self::Qr => "Drag around the QR code · Esc cancels".into(),
            Self::Measure => "Drag to measure in pixels · Esc cancels".into(),
            Self::Color => source
                .zip(at)
                .and_then(|(source, at)| color_at(source, at))
                .map_or("Click to copy a color · Esc cancels".into(), |color| {
                    format!("{color} · Click to copy · Esc cancels").into()
                }),
        }
    }
}

fn color_at(source: &CapturedImage, [x, y]: [f32; 2]) -> Option<String> {
    if x < 0. || y < 0. {
        return None;
    }
    let [r, g, b, _] = source.pixels.get_pixel_checked(x as u32, y as u32)?.0;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

fn read(tool: ScreenTool, pixels: image::RgbaImage) -> Result<String, String> {
    let tools = TOOLS.get().ok_or("This tool is not available here.")?;
    match tool {
        ScreenTool::Text => (tools.text)(pixels),
        ScreenTool::Qr => (tools.qr)(pixels),
        ScreenTool::Color | ScreenTool::Measure => unreachable!("answered without pixels work"),
    }
    .map_err(|error| format!("{error:#}"))
}

impl CaptureWorkspace {
    pub(super) fn start_screen_tool(&mut self, tool: ScreenTool, cx: &mut Context<Self>) {
        if self.image_input_busy() || self.tool_busy {
            return;
        }
        self.edit_selection = false;
        self.screen_tool = Some(tool);
        self.open_overlays(OverlayMode::Fullscreen, cx);
        if !self.capturing {
            self.screen_tool = None;
        }
    }

    pub(super) fn run_screen_tool(
        &mut self,
        tool: ScreenTool,
        source: CapturedImage,
        region: app_core::PixelRegion,
        at: [f32; 2],
        cx: &mut Context<Self>,
    ) {
        if self.capturing || self.copying || self.saving || self.quitting || self.tool_busy {
            return;
        }
        self.close_overlays(cx);
        match tool {
            ScreenTool::Color => {
                let color = color_at(&source, at).ok_or("No pixel at this position.".into());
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
                    read(tool, Arc::unwrap_or_clone(shot.pixels))
                },
                cx,
            ),
        }
    }

    pub(super) fn run_image_tool(
        &mut self,
        tool: ScreenTool,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.spawn_tool(
            tool.result_name(),
            move || {
                let pixels = app_core::load_saved_image(&path, || false)
                    .map_err(|error| format!("{error:#}"))?;
                read(tool, pixels)
            },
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
        use gpui::component::notification::Notification;
        let note = match result {
            Ok(value) if value.trim().is_empty() => {
                self.capture_status = format!("{name}: nothing found. Clipboard unchanged.");
                Notification::warning(self.capture_status.clone())
            }
            Ok(value) => {
                let value = value.trim().to_owned();
                let mut preview: String = value.chars().take(80).collect();
                if preview.len() < value.len() {
                    preview.push('…');
                }
                self.capture_status = format!("{name} copied");
                self.clipboard_status = format!("{name} copied to clipboard");
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(value));
                Notification::success(preview).title(self.capture_status.clone())
            }
            Err(error) => {
                self.capture_status = format!("{name}: {error}");
                Notification::error(error).title(format!("{name} not copied"))
            }
        };
        self.show_notification(note, cx);
        cx.notify();
    }

    /// Short-lived message in the app window; the status line keeps the same text.
    pub(super) fn show_notification(
        &self,
        note: gpui::component::notification::Notification,
        cx: &mut Context<Self>,
    ) {
        use gpui::component::WindowExt as _;
        let Some(control) = self.control else {
            return;
        };
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| window.push_notification(note, cx))
                .ok();
        });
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
        assert_eq!(color_at(&shot, [1.7, 0.2]).as_deref(), Some("#FF0AAB"));
        assert_eq!(color_at(&shot, [2., 0.]), None);
        assert_eq!(color_at(&shot, [-0.1, 0.]), None);
        assert!(
            ScreenTool::Color
                .instruction(Some(&shot), Some([0., 0.]))
                .starts_with("#000AAB")
        );
    }
}
