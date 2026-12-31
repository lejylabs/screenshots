//! Images pinned above all other windows. Each one keeps only its own pixels and closes with them.
use super::*;

/// A bound for memory, not a feature limit anyone should notice.
const MAX: usize = 12;
/// Decoded pixels of all pinned images together; about seven full 4K screens.
const MAX_BYTES: usize = 256 * 1024 * 1024;

/// How a pinned image is shown. The next one starts like the last one was left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Look {
    /// Percent.
    opacity: u8,
    border: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { opacity: 100, border: false }
    }
}

impl Look {
    /// Never so faint that it cannot be found again.
    fn fade(&mut self, more_visible: bool) {
        let step = if more_visible { 10 } else { -10 };
        self.opacity = self.opacity.saturating_add_signed(step).clamp(20, 100);
    }
}

#[derive(Default)]
pub(super) struct Pins {
    look: Look,
    open: usize,
    /// An image is being prepared; the graphics must stay attached for it.
    preparing: usize,
    bytes: usize,
    /// Ready, but the graphics are not attached yet. Counted as preparing.
    waiting: Vec<(Arc<gpui::RenderImage>, Option<Origin>)>,
}

impl Pins {
    pub(super) fn active(&self) -> bool {
        self.open + self.preparing > 0
    }
}

/// Where the picture was on the screen, if it was just taken from there.
struct Origin {
    display: String,
    region: app_core::PixelRegion,
    display_width: u32,
}

fn picture_bytes(picture: &gpui::RenderImage) -> usize {
    let size = picture.size(0);
    size.width.0.max(0) as usize * size.height.0.max(0) as usize * 4
}

/// Pixels that something else still holds are shown without a second copy.
fn pin_render_image(pixels: Arc<image::RgbaImage>) -> Arc<gpui::RenderImage> {
    match Arc::try_unwrap(pixels) {
        Ok(pixels) => thumbnail_render_image(pixels),
        Err(shared) => Arc::new(gpui::RenderImage::from_shared_rgba(shared)),
    }
}

fn picture_pixels(picture: &gpui::RenderImage) -> Option<image::RgbaImage> {
    let size = picture.size(0);
    let mut pixels = picture.bgra_bytes(0)?.into_owned();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)
}

impl CaptureWorkspace {
    pub(super) fn pin_region(
        &mut self,
        source: CapturedImage,
        region: app_core::PixelRegion,
        cx: &mut Context<Self>,
    ) {
        let origin = Origin {
            display: source.display_id.clone(),
            region,
            display_width: source.width,
        };
        self.prepare_pin(
            move || {
                let shot = app_core::crop_snapshot(&source, region)
                    .map_err(|error| format!("{error:#}"))?;
                drop(source);
                Ok(shot.pixels)
            },
            Some(origin),
            cx,
        );
        self.close_overlays(cx);
        self.finish_quit_if_idle(cx);
    }

    pub(super) fn pin_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.prepare_pin(
            move || {
                app_core::load_saved_image(&path, || false)
                    .map(Arc::new)
                    .map_err(|error| format!("{error:#}"))
            },
            None,
            cx,
        );
    }

    /// Pixels that are in memory anyway.
    pub(super) fn pin_pixels(&mut self, pixels: Arc<image::RgbaImage>, cx: &mut Context<Self>) {
        self.prepare_pin(move || Ok(pixels), None, cx);
    }

    /// Called whenever the graphics may have been attached or detached.
    pub(super) fn open_waiting_pins(&mut self, cx: &mut Context<Self>) {
        if self.pins.waiting.is_empty() || self.switching_graphics {
            return;
        }
        let waiting = std::mem::take(&mut self.pins.waiting);
        if self.quitting {
            self.pins.preparing = self.pins.preparing.saturating_sub(waiting.len());
            return;
        }
        for (picture, origin) in waiting {
            self.open_pin(picture, origin, cx);
        }
    }

    pub(super) fn pin_latest(&mut self, cx: &mut Context<Self>) {
        if let Some(shot) = &self.last_capture {
            let pixels = shot.pixels.clone();
            self.prepare_pin(move || Ok(pixels), None, cx);
        } else if let Some(path) = self.last_saved.clone() {
            self.pin_file(path, cx);
        }
    }

    fn prepare_pin(
        &mut self,
        load: impl FnOnce() -> Result<Arc<image::RgbaImage>, String> + Send + 'static,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if self.quitting {
            return;
        }
        if self.pins.open + self.pins.preparing >= MAX {
            self.capture_status = format!("Not pinned · Close one of the {MAX} pinned images first");
            cx.notify();
            return;
        }
        self.pins.preparing += 1;
        cx.spawn(async move |this, cx| {
            let picture = cx
                .background_spawn(async move { load().map(pin_render_image) })
                .await;
            this.update(cx, |this, cx| match picture {
                Ok(picture)
                    if !this.quitting
                        && this.pins.bytes + picture_bytes(&picture) <= MAX_BYTES =>
                {
                    this.open_pin(picture, origin, cx)
                }
                result => {
                    let result = result.and_then(|_| {
                        if this.quitting {
                            Ok(())
                        } else {
                            Err("Close a pinned image first; together they are too large".into())
                        }
                    });
                    this.pins.preparing -= 1;
                    if let Err(error) = result {
                        this.capture_status = format!("Not pinned: {error}");
                        if this.control.is_none() {
                            tools::notify("Not pinned", error, cx);
                        }
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn open_pin(
        &mut self,
        picture: Arc<gpui::RenderImage>,
        origin: Option<Origin>,
        cx: &mut Context<Self>,
    ) {
        if !self.graphics {
            self.pins.waiting.push((picture, origin));
            // Does nothing while they are being switched; the end of that asks again.
            self.attach_ui(UiRequest::Pins, cx);
            return;
        }
        let owner = cx.entity().downgrade();
        let displays = cx.displays();
        let from = origin
            .as_ref()
            .and_then(|origin| {
                displays
                    .iter()
                    .find(|display| u64::from(display.id()).to_string() == origin.display)
            })
            .cloned();
        let placed = from.is_some();
        let Some(display) = from.or_else(|| cx.primary_display()) else {
            self.pins.preparing -= 1;
            self.finish_quit_if_idle(cx);
            return;
        };
        let bytes = picture_bytes(&picture);
        self.pins.bytes += bytes;
        let pixels = picture.size(0);
        let pixels = [pixels.width.0 as f32, pixels.height.0 as f32];
        let (bounds, scale) = match origin.filter(|_| placed) {
            Some(origin) => {
                let area = display.bounds();
                let scale = origin.display_width as f32 / f32::from(area.size.width);
                let corner = area.origin
                    + point(
                        px(origin.region.x as f32 / scale),
                        px(origin.region.y as f32 / scale),
                    );
                (
                    Bounds::new(corner, size(px(pixels[0] / scale), px(pixels[1] / scale))),
                    scale,
                )
            }
            None => {
                let area = display.visible_bounds();
                let fit = (f32::from(area.size.width) * 0.6 / pixels[0])
                    .min(f32::from(area.size.height) * 0.6 / pixels[1])
                    .min(1.);
                let extent = size(px(pixels[0] * fit), px(pixels[1] * fit));
                (Bounds::centered_at(area.center(), extent), 1. / fit)
            }
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: Some(display.id()),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            window_background: WindowBackgroundAppearance::Transparent,
            is_movable: true,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let look = self.pins.look;
        // Its first frame must not read this controller while it is being updated.
        cx.defer(move |cx| {
            let pin_owner = owner.clone();
            let opened = cx.open_kit_window(options, move |_, cx| {
                cx.new(|cx| Pin::new(pin_owner, picture, scale, look, cx))
            });
            owner
                .update(cx, |this, cx| {
                    this.pins.preparing -= 1;
                    match opened {
                        Ok(_) => this.pins.open += 1,
                        Err(error) => {
                            this.pins.bytes = this.pins.bytes.saturating_sub(bytes);
                            tracing::warn!(%error, "could not pin the image");
                            this.capture_status = "Not pinned: no window available".into();
                        }
                    }
                    this.finish_quit_if_idle(cx);
                    cx.notify();
                })
                .ok();
        });
    }
}

pub(super) struct Pin {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    picture: Arc<gpui::RenderImage>,
    /// Image pixels per window unit.
    scale: f32,
    look: Look,
    hovered: bool,
    /// The buttons cover the image, which is not hovered below them.
    on_buttons: bool,
    copied: bool,
    focus: FocusHandle,
}

impl Pin {
    fn new(
        owner: gpui::WeakEntity<CaptureWorkspace>,
        picture: Arc<gpui::RenderImage>,
        scale: f32,
        look: Look,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this: &mut Self, cx| {
            let owner = this.owner.clone();
            let bytes = picture_bytes(&this.picture);
            cx.defer(move |cx| {
                owner
                    .update(cx, |owner, cx| {
                        owner.pins.open = owner.pins.open.saturating_sub(1);
                        owner.pins.bytes = owner.pins.bytes.saturating_sub(bytes);
                        owner.finish_quit_if_idle(cx);
                    })
                    .ok();
            });
        })
        .detach();
        Self {
            owner,
            picture,
            scale,
            look,
            hovered: false,
            on_buttons: false,
            copied: false,
            focus: cx.focus_handle(),
        }
    }

    fn zoom(&mut self, steps: f32, window: &mut Window) {
        let image = self.picture.size(0);
        let [width, height] = [image.width.0 as f32, image.height.0 as f32];
        // Keep at least a visible corner and never more than eight times the pixels.
        let smallest = (width.min(height) / 48.).max(0.125);
        self.scale = (self.scale * 1.1_f32.powf(-steps)).clamp(0.125, smallest);
        window.resize(size(px(width / self.scale), px(height / self.scale)));
    }

    fn change_look(&mut self, change: impl FnOnce(&mut Look), cx: &mut Context<Self>) {
        change(&mut self.look);
        let look = self.look;
        self.owner.update(cx, |owner, _| owner.pins.look = look).ok();
        cx.notify();
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let clipboard = owner.read(cx).clipboard.clone();
        let picture = self.picture.clone();
        cx.spawn(async move |this, cx| {
            let copied = cx
                .background_spawn(async move {
                    let image = picture_pixels(&picture).ok_or("the picture is incomplete")?;
                    clipboard
                        .lock()
                        .map_err(|error| error.to_string())?
                        .copy_image(&image)
                        .map_err(|error| format!("{error:#}"))
                })
                .await;
            this.update(cx, |this, cx| {
                match copied {
                    Ok(_) => this.copied = true,
                    Err(error) => tools::notify("Not copied", error, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Pin {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::ActiveTheme as _;
        use crate::ui::{Button, Disableable as _, IconName, Selectable as _, Sizable as _};
        use workspace::ui_button;
        let look = self.look;
        let frame = rgb(theme::current(cx).capture);
        let fade = |id: &'static str, icon, name: &'static str, more: bool, end: bool| {
            Button::new(id)
                .ghost()
                .small()
                .icon(icon)
                .accessibility_label(tr(name))
                .disabled(end)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_look(|look| look.fade(more), cx)
                }))
        };
        let colors = cx.theme().colors;
        let this = cx.entity().downgrade();
        div()
            .id("pin")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            // Behind a faded image is the desktop, not a surface.
            .when(look.opacity == 100, |view| view.bg(colors.background))
            .cursor_move()
            // Windows moves the window itself from a caption area.
            .window_control_area(gpui::WindowControlArea::Drag)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus, cx);
                    if cfg!(not(target_os = "windows")) {
                        window.start_window_move();
                    }
                }),
            )
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => window.remove_window(),
                    "c" if event.keystroke.modifiers.secondary(cx) => this.copy(cx),
                    _ => {}
                }
            }))
            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, window, cx| {
                let y = f32::from(event.delta.pixel_delta(px(20.)).y);
                if y != 0. && event.modifiers.secondary(cx) {
                    this.change_look(|look| look.fade(y > 0.), cx);
                } else if y != 0. {
                    this.zoom(y.signum(), window);
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.hovered = *hovered;
                this.copied = false;
                cx.notify();
            }))
            .child(
                gpui::img(gpui::ImageSource::Render(self.picture.clone()))
                    .size_full()
                    .object_fit(gpui::ObjectFit::Fill)
                    .opacity(f32::from(look.opacity) / 100.),
            )
            .when(look.border, |view| {
                view.child(div().absolute().inset_0().border_2().border_color(frame))
            })
            .when(self.hovered || self.on_buttons, |view| {
                view.child(
                    div()
                        .id("pin-buttons")
                        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                            this.on_buttons = *hovered;
                            cx.notify();
                        }))
                        .absolute()
                        .top_1()
                        .right_1()
                        .occlude()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .p_1()
                        .rounded_md()
                        .bg(colors.background)
                        .child(fade("pin-fainter", IconName::Minus, "More transparent", false, look.opacity == 20))
                        .child(div().text_sm().child(format!("{} %", look.opacity)))
                        .child(fade("pin-stronger", IconName::Plus, "Less transparent", true, look.opacity == 100))
                        .child(
                            Button::new("pin-border")
                                .ghost()
                                .small()
                                .label(tr("Border"))
                                .selected(look.border)
                                .toggled(look.border)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.change_look(|look| look.border = !look.border, cx)
                                })),
                        )
                        .child(ui_button(
                            cx,
                            "pin-copy",
                            if self.copied { "Copied" } else { "Copy" },
                            false,
                            false,
                            move |_, _, cx| {
                                this.update(cx, |this, cx| this.copy(cx)).ok();
                            },
                        ))
                        .child(ui_button(
                            cx,
                            "pin-close",
                            "Close",
                            false,
                            false,
                            |_, window, _| window.remove_window(),
                        )),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_shares_a_held_capture_and_still_counts_and_copies_it() {
        let pixels = Arc::new(image::RgbaImage::from_fn(3, 2, |x, y| {
            image::Rgba([x as u8, y as u8, 9, 200])
        }));
        let shared = pin_render_image(pixels.clone());
        assert_eq!(Arc::strong_count(&pixels), 2, "no second copy");
        let own = pin_render_image(Arc::new((*pixels).clone()));
        for picture in [shared, own] {
            assert_eq!(picture_bytes(&picture), 24);
            assert_eq!(picture_pixels(&picture).as_ref(), Some(&*pixels));
        }
    }

    #[gpui::test]
    fn a_pinned_file_opens_zooms_and_releases_the_graphics(cx: &mut gpui::TestAppContext) {
        let handle = ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                this.prepare_pin(|| Ok(Arc::new(image::RgbaImage::new(200, 100))), None, cx);
                assert!(this.pins.active());
            })
            .unwrap();
        cx.run_until_parked();
        let pin = cx
            .windows()
            .into_iter()
            .find(|window| *window != gpui::AnyWindowHandle::from(handle))
            .expect("pin window");
        handle
            .update(cx, |this, _, _| assert_eq!((this.pins.open, this.pins.preparing, this.pins.bytes), (1, 0, 80_000)))
            .unwrap();
        // The next pinned image starts with the look of this one.
        let shown = cx.update(|cx| WindowHandle::<Pin>::from_handle(pin, cx)).unwrap();
        shown
            .update(cx, |this, _, cx| {
                this.change_look(|look| (0..20).for_each(|_| look.fade(false)), cx);
                this.change_look(|look| look.border = true, cx);
                this.hovered = true;
            })
            .unwrap();
        cx.update_window(pin, |_, window, cx| {
            use crate::ui::test::TestWindowExt as _;
            window.render_frame(cx);
            window.click("pin-stronger", cx);
            window.render_frame(cx);
        })
        .unwrap();
        handle
            .update(cx, |this, _, _| assert_eq!(this.pins.look, Look { opacity: 30, border: true }))
            .unwrap();
        pin.update(cx, |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, cx| {
                assert!(!this.pins.active() && this.pins.bytes == 0);
                this.pins.bytes = MAX_BYTES - 79_999;
                this.prepare_pin(|| Ok(Arc::new(image::RgbaImage::new(200, 100))), None, cx);
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, cx| {
                assert!(!this.pins.active() && this.capture_status.contains("too large"));
                this.pins.bytes = 0;
                this.prepare_pin(|| Err("broken".into()), None, cx);
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert!(!this.pins.active());
                assert_eq!(this.capture_status, "Not pinned: broken");
            })
            .unwrap();
    }
}
