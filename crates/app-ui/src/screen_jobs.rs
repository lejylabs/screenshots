//! Work that watches one area of the screen for a while: scrolling captures and recordings.
//! While it runs, the app counts as capturing and keeps its own window out of the way.
use super::*;
use app_core::{RecordingControl, RecordingFormat, RecordingOptions, ScreenArea};
use workspace::{clock, file_size};

/// The textures of the editor cannot be taller.
const TALLEST_FOR_EDITOR: u32 = 16_384;

pub(super) struct Recording {
    control: RecordingControl,
    window: Option<WindowHandle<RecordingBar>>,
}

#[cfg(test)]
impl Recording {
    pub(super) fn for_test() -> Self {
        Self { control: RecordingControl::default(), window: None }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum H265 {
    Unknown,
    Asking,
    Known(bool),
}

/// The microphones and cameras, known while the settings are open.
pub(super) enum Devices {
    Unknown,
    Asking,
    Known(app_core::RecordingDevices),
}

impl CaptureWorkspace {
    pub(super) fn ask_for_devices(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.recording_devices, Devices::Unknown) {
            return;
        }
        self.recording_devices = Devices::Asking;
        let asked = cx.background_spawn(async { app_core::recording_devices() });
        cx.spawn(async move |this, cx| {
            let known = asked.await;
            this.update(cx, |this, cx| {
                if matches!(this.recording_devices, Devices::Asking) {
                    this.recording_devices = Devices::Known(known);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Starts a short process at most once per start of the app.
    pub(super) fn ask_for_h265(&mut self, cx: &mut Context<Self>) {
        if self.h265 != H265::Unknown {
            return;
        }
        self.h265 = H265::Asking;
        let asked = cx.background_spawn(async { app_core::can_record_h265() });
        cx.spawn(async move |this, cx| {
            let known = asked.await;
            this.update(cx, |this, cx| {
                this.h265 = H265::Known(known);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// What the message about a finished recording says.
fn recording_detail(file: &app_core::FinishedRecording) -> String {
    if file.width == 0 {
        return format!("{} · {}", clock(file.length), file_size(file.bytes));
    }
    let mut detail = format!(
        "{} × {} · {} · {}",
        file.width,
        file.height,
        clock(file.length),
        file_size(file.bytes)
    );
    if file.no_h265 {
        detail.push_str(" · H.264, because H.265 did not work");
    }
    detail
}

#[cfg(test)]
#[test]
fn a_recording_says_when_it_could_not_be_h265() {
    let mut file = app_core::FinishedRecording {
        path: "a.mp4".into(),
        width: 640,
        height: 400,
        length: std::time::Duration::from_secs(5),
        bytes: 2048,
        no_h265: false,
    };
    assert!(!recording_detail(&file).contains("H.26"));
    file.no_h265 = true;
    assert!(recording_detail(&file).ends_with(" · H.264, because H.265 did not work"));
}

/// The selected area in desktop pixels.
pub(super) fn desktop_area(
    source: &CapturedImage,
    region: app_core::PixelRegion,
) -> Result<ScreenArea, String> {
    let display = source
        .display_geometry
        .filter(|display| (display.width, display.height) == (source.width, source.height))
        .ok_or("The position of this display is unknown")?;
    Ok(ScreenArea {
        x: display.x + region.x as i32,
        y: display.y + region.y as i32,
        width: region.width,
        height: region.height,
    })
}

impl CaptureWorkspace {
    /// Hides the selection and returns what the worker waits for before it reads the screen.
    pub(super) fn begin_screen_job(
        &mut self,
        cx: &mut Context<Self>,
    ) -> impl FnOnce() -> Result<(), String> + Send + use<> {
        let hidden: Vec<_> =
            self.overlays.iter().filter_map(|handle| handle.read(cx).ok()?.native).collect();
        self.screen_job = true;
        self.close_overlays(cx);
        self.begin_capturing(cx);
        move || {
            let wait = || -> anyhow::Result<()> {
                for window in &hidden {
                    window.wait_until_hidden()?;
                }
                app_core::wait_for_desktop_compositor()?;
                app_core::wait_for_desktop_compositor()
            };
            wait().map_err(|error| format!("{error:#}"))
        }
    }

    pub(super) fn end_screen_job(&mut self, cx: &mut Context<Self>) {
        self.screen_job = false;
        self.finish_capturing(cx);
    }

    pub(super) fn screen_job_failed(
        &mut self,
        title: &'static str,
        error: String,
        cx: &mut Context<Self>,
    ) {
        self.capture_status = format!("{title}: {error}");
        if self.control.is_none() {
            tools::notify(title, error.clone(), cx);
        }
        self.show_notification(
            crate::ui::Notification::error(tr(error)).title(tr(title)),
            cx,
        );
    }

    pub(super) fn capture_scrolling(
        &mut self,
        source: CapturedImage,
        region: app_core::PixelRegion,
        cx: &mut Context<Self>,
    ) {
        let area = match desktop_area(&source, region) {
            Ok(area) => area,
            Err(error) => {
                self.close_overlays(cx);
                self.screen_job_failed("Not captured", error, cx);
                return;
            }
        };
        let profile = self
            .shortcut_output()
            .unwrap_or_else(|| self.output_profile_for_task(Some(1)));
        // A long page gets a frame only when its own shortcut asks for it.
        let style = self.shortcut_style().unwrap_or(app_core::ImageStyle {
            automatic: false,
            ..Default::default()
        });
        self.note_selection(&source, region);
        let ready = self.begin_screen_job(cx);
        self.capture_status = "Scrolling… Move the mouse to stop, Esc cancels".into();
        let cancel = self.native_capture_cancel.clone().expect("a capture just began");
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    ready()?;
                    let started = std::time::Instant::now();
                    // The frozen display is no longer needed while the area scrolls.
                    let mut source = source;
                    source.pixels = Arc::default();
                    let (pixels, end) =
                        app_core::capture_scrolling_area(area, &|| cancel.check().is_err())
                            .map_err(|error| format!("{error:#}"))?;
                    let shot = CapturedImage {
                        width: pixels.width(),
                        height: pixels.height(),
                        pixels: Arc::new(pixels),
                        elapsed_ms: started.elapsed().as_millis(),
                        display_geometry: None,
                        desktop_layout: None,
                        ..source
                    };
                    let too_tall = shot.height > TALLEST_FOR_EDITOR;
                    let profile = if too_tall && profile == CaptureOutputProfile::AnnotateFirst {
                        CaptureOutputProfile::SaveAndCopy
                    } else {
                        profile
                    };
                    let (shot, render) = if profile == CaptureOutputProfile::AnnotateFirst {
                        let render = render_frame(&shot);
                        (shot, render)
                    } else {
                        let shot = automatic_style(shot, style);
                        let render = render_thumbnail(&shot);
                        (shot, render)
                    };
                    Ok::<_, String>((shot, render, profile, end))
                })
                .await;
            this.update(cx, |this, cx| {
                this.end_screen_job(cx);
                if this.quitting {
                    this.finish_quit_if_idle(cx);
                    return;
                }
                this.restore_control(cx);
                match result {
                    Ok((shot, render, profile, end)) => {
                        let size = format!("{} × {}", shot.width, shot.height);
                        this.capture_status = match end {
                            app_core::ScrollEnd::Bottom => format!("Scrolled to the end · {size}"),
                            app_core::ScrollEnd::Stopped => format!("Stopped · {size}"),
                            app_core::ScrollEnd::Limit => format!("Largest size reached · {size}"),
                            app_core::ScrollEnd::Lost => {
                                format!("Ended early, the content changed · {size}")
                            }
                        };
                        if matches!(end, app_core::ScrollEnd::Lost | app_core::ScrollEnd::Limit) {
                            let note = this.capture_status.clone();
                            if this.control.is_none() {
                                tools::notify("Scrolling capture", note.clone(), cx);
                            }
                            this.show_notification(
                                crate::ui::Notification::warning(tr(note)),
                                cx,
                            );
                        }
                        this.finish_quick_capture(vec![shot], render, profile, cx);
                    }
                    Err(error) => this.screen_job_failed("Not captured", error, cx),
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn recording(&self) -> bool {
        self.recording.is_some()
    }

    pub(super) fn recording_paused(&self) -> Option<bool> {
        self.recording.as_ref().map(|recording| recording.control.paused())
    }

    pub(super) fn pause_recording(&mut self, cx: &mut Context<Self>) {
        if let Some(recording) = &self.recording {
            recording.control.pause(!recording.control.paused());
            if let Some(window) = recording.window {
                cx.defer(move |cx| {
                    window.update(cx, |_, window, _| window.refresh()).ok();
                });
            }
        }
    }

    pub(super) fn end_recording(&mut self) {
        if let Some(recording) = &self.recording {
            recording.control.stop();
        }
    }

    pub(super) fn start_recording(
        &mut self,
        source: CapturedImage,
        region: app_core::PixelRegion,
        format: RecordingFormat,
        cx: &mut Context<Self>,
    ) {
        let target = desktop_area(&source, region).and_then(|area| {
            let folder = self.output_directory.clone().ok_or("No folder is chosen")?;
            Ok((area, folder))
        });
        let (area, folder) = match target {
            Ok(target) => target,
            Err(error) => {
                self.close_overlays(cx);
                self.screen_job_failed("Not recorded", error, cx);
                return;
            }
        };
        self.note_selection(&source, region);
        let bar = bar_options(&source, region, BAR[0], cx);
        self.record(area, folder, format, bar, cx);
    }

    /// Starts at once, because there is no area to choose. The same command ends it.
    pub(super) fn start_sound_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording() {
            self.end_recording();
            return;
        }
        if self.capture_input_busy() || self.tool_busy || self.capture_waits_for_output(cx) {
            return;
        }
        let Some(folder) = self.output_directory.clone() else {
            self.screen_job_failed("Not recorded", "No folder is chosen".into(), cx);
            return;
        };
        if !self.graphics {
            self.attach_ui(UiRequest::Sound, cx);
            return;
        }
        self.capture_origin = CaptureOrigin::Unknown;
        let bar = cx
            .primary_display()
            .map(|display| bar_window(&*display, display.visible_bounds(), BAR[0]));
        let nothing = ScreenArea { x: 0, y: 0, width: 0, height: 0 };
        self.record(nothing, folder, RecordingFormat::Sound, bar, cx);
    }

    fn record(
        &mut self,
        area: ScreenArea,
        folder: PathBuf,
        format: RecordingFormat,
        bar: Option<WindowOptions>,
        cx: &mut Context<Self>,
    ) {
        let origin = self.capture_origin.clone();
        let remember_window = self.preferences.remember_window;
        let backend = self.backend.clone();
        let ready = self.begin_screen_job(cx);
        let control = RecordingControl::default();
        self.recording = Some(Recording {
            control: control.clone(),
            window: None,
        });
        self.follow_fullscreen(cx);
        self.capture_status = "Recording…".into();
        let choice = self.preferences.recording.clone();
        let options = RecordingOptions {
            format,
            pointer: choice.pointer,
            // A recording of sound needs at least one of the two.
            computer_sound: choice.computer_sound
                || (format == RecordingFormat::Sound && !choice.microphone),
            microphone: choice.microphone,
            microphone_device: choice.microphone_device.map(|device| device.id),
            camera: choice.camera,
            camera_device: choice.camera_device.map(|device| device.id),
            camera_corner: choice.camera_corner,
            camera_shape: choice.camera_shape,
            highlight_pointer: choice.highlight_pointer,
            smooth: choice.smooth,
            quality: choice.quality,
            h265: choice.h265,
            countdown: std::time::Duration::from_secs(choice.countdown_seconds.into()),
            length: (choice.length_seconds > 0)
                .then(|| std::time::Duration::from_secs(choice.length_seconds.into())),
        };
        self.open_recording_bar(bar, options.clone(), cx);
        let naming = self.naming();
        let database = self.history_database.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    ready()?;
                    // The window may be closed when the recording ends.
                    let origin = if remember_window || naming.needs_window() {
                        origin.resolve(&backend)
                    } else {
                        origin
                    };
                    let record = || {
                        let (title, app) = origin.names();
                        let details = app_core::NameDetails {
                            app,
                            title,
                            width: area.width,
                            height: area.height,
                            recording: true,
                        };
                        let path =
                            naming.path(&folder, details, format.extension(), database.as_deref())?;
                        app_core::record_screen_area(area, options, path, &control)
                    };
                    let file = record().map_err(|error: anyhow::Error| format!("{error:#}"))?;
                    Ok::<_, String>(file.map(|file| {
                        let listed = match &database {
                            Some(database) => app_core::record_saved_recording(
                                database,
                                &file.path,
                                file.width,
                                file.height,
                                file.bytes,
                            )
                            .map(|()| {
                                if remember_window {
                                    let library = app_core::HistoryLibrary::new(database.clone());
                                    origin.record(&backend, &library, &file.path);
                                }
                            })
                            .map_err(|error| format!("{error:#}")),
                            None => Err("History storage is unavailable".to_owned()),
                        };
                        (file, listed)
                    }))
                })
                .await;
            this.update(cx, |this, cx| {
                this.close_recording_bar(cx);
                this.end_screen_job(cx);
                if !this.quitting {
                    this.restore_control(cx);
                    match result {
                        Ok(Some((file, listed))) => {
                            let detail = recording_detail(&file);
                            let title = match format {
                                RecordingFormat::Video => "Video saved",
                                RecordingFormat::Gif => "GIF saved",
                                RecordingFormat::Sound => "Sound saved",
                            };
                            this.capture_status = format!("{title} · {detail}");
                            this.show_file_message(title, file.path, detail, cx);
                            match listed {
                                Ok(()) => this.refresh_history(None, cx),
                                Err(error) => this.capture_status.push_str(&format!(
                                    " · Not added to the library: {error}"
                                )),
                            }
                        }
                        Ok(None) => this.capture_status = "Recording discarded".into(),
                        Err(error) => this.screen_job_failed("Not recorded", error, cx),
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

    pub(super) fn close_recording_bar(&mut self, cx: &mut Context<Self>) {
        let recording = self.recording.take();
        self.follow_fullscreen(cx);
        if let Some(window) = recording.and_then(|recording| recording.window) {
            cx.defer(move |cx| {
                window.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
    }

    fn open_recording_bar(
        &mut self,
        bar: Option<WindowOptions>,
        recording: RecordingOptions,
        cx: &mut Context<Self>,
    ) {
        let Some(control) = self.recording.as_ref().map(|recording| recording.control.clone())
        else {
            return;
        };
        let Some(options) = bar else {
            return;
        };
        let owner = cx.entity().downgrade();
        cx.defer(move |cx| {
            let bar_control = control.clone();
            let opened = cx.open_kit_window(options, move |window, cx| {
                // It may lie inside the area when there is no other room.
                if !native_window(window).is_ok_and(|window| window.exclude_from_capture()) {
                    tracing::warn!("the recording controls may be visible in the recording");
                }
                cx.new(|cx| RecordingBar::new(bar_control, recording, cx))
            });
            owner
                .update(cx, |this, cx| match (opened, &mut this.recording) {
                    (Ok(window), Some(recording)) => recording.window = Some(window),
                    (Ok(window), None) => {
                        // It already ended.
                        cx.defer(move |cx| {
                            window.update(cx, |_, window, _| window.remove_window()).ok();
                        });
                    }
                    (Err(error), _) => {
                        // Without its stop button a recording must not go on.
                        tracing::warn!(%error, "could not show the recording controls");
                        control.discard();
                    }
                })
                .ok();
        });
    }
}

const BAR: [f32; 2] = [390., 44.];

/// A small window next to the area that never takes the focus.
pub(super) fn bar_options(
    source: &CapturedImage,
    region: app_core::PixelRegion,
    width: f32,
    cx: &App,
) -> Option<WindowOptions> {
    let display = cx
        .displays()
        .into_iter()
        .find(|display| u64::from(display.id()).to_string() == source.display_id)
        .or_else(|| cx.primary_display())?;
    let screen = display.bounds();
    let scale = source.width as f32 / f32::from(screen.size.width);
    let units = |pixels: u32| px(pixels as f32 / scale);
    let area = Bounds::new(
        screen.origin + point(units(region.x), units(region.y)),
        size(units(region.width), units(region.height)),
    );
    Some(bar_window(&*display, area, width))
}

fn bar_window(
    display: &dyn gpui::PlatformDisplay,
    area: Bounds<Pixels>,
    width: f32,
) -> WindowOptions {
    let place = bar_place(area, display.visible_bounds(), width);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(place)),
        display_id: Some(display.id()),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: true,
        is_resizable: false,
        is_minimizable: false,
        ..Default::default()
    }
}

/// Below the area, above it, or inside its lower edge.
fn bar_place(area: Bounds<Pixels>, screen: Bounds<Pixels>, width: f32) -> Bounds<Pixels> {
    let extent = size(px(width), px(BAR[1]));
    let gap = px(10.);
    let y = if area.bottom() + gap + extent.height <= screen.bottom() {
        area.bottom() + gap
    } else if area.top() - gap - extent.height >= screen.top() {
        area.top() - gap - extent.height
    } else {
        screen.bottom() - gap - extent.height
    };
    let x = (area.center().x - extent.width / 2.)
        .min(screen.right() - extent.width)
        .max(screen.left());
    Bounds::new(point(x, y), extent)
}

pub(super) struct RecordingBar {
    control: RecordingControl,
    options: RecordingOptions,
    opened: std::time::Instant,
    _tick: gpui::Task<()>,
}

impl RecordingBar {
    fn new(control: RecordingControl, options: RecordingOptions, cx: &mut Context<Self>) -> Self {
        Self {
            control,
            options,
            opened: std::time::Instant::now(),
            // Lives as long as this window: one update per second for the clock.
            _tick: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(1))
                        .await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }),
        }
    }
}

impl Render for RecordingBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::ActiveTheme as _;
        use workspace::ui_button;
        let colors = cx.theme().colors;
        let ended = self.control.ended();
        let paused = self.control.paused();
        let recorded = self.control.recorded();
        let finished = self.control.finished().filter(|_| !self.control.discarded());
        let text = if let Some(percent) = finished {
            format!("Finishing… {percent} %")
        } else if ended {
            "Finishing…".to_owned()
        } else if let Some(recorded) = recorded {
            let kind = match (paused, self.options.format) {
                (true, _) => "Paused",
                (false, RecordingFormat::Video) => "Video",
                (false, RecordingFormat::Gif) => "GIF",
                (false, RecordingFormat::Sound) => "Sound",
            };
            format!("{kind} {} / {}", clock(recorded), clock(self.options.longest()))
        } else {
            match self.options.countdown.saturating_sub(self.opened.elapsed()).as_secs_f32() {
                left if left > 0. => format!("Starts in {}", left.ceil()),
                _ => "Starting…".to_owned(),
            }
        };
        div()
            .id("recording-bar")
            .size_full()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(colors.background)
            .text_color(colors.foreground)
            .border_1()
            .border_color(colors.border)
            .child(
                div()
                    .size_2p5()
                    .flex_none()
                    .rounded_full()
                    .bg(gpui::rgb(0xe53535)),
            )
            .child(div().flex_1().min_w_0().truncate().text_sm().child(tr(text)))
            .child(ui_button(
                cx,
                "recording-pause",
                if paused { "Resume" } else { "Pause" },
                ended || recorded.is_none(),
                false,
                cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.control.pause(!this.control.paused());
                    // The tray icon shows the pause too.
                    if let Some(owner) = cx.try_global::<ResidentController>() {
                        owner.0.clone().update(cx, |_, cx| cx.notify());
                    }
                    cx.notify();
                }),
            ))
            .child(ui_button(
                cx,
                "recording-discard",
                "Discard",
                ended && finished.is_none(),
                false,
                cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.control.discard();
                    cx.notify();
                }),
            ))
            .child(ui_button(
                cx,
                "recording-stop",
                "Stop",
                ended,
                true,
                cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.control.stop();
                    cx.notify();
                }),
            ))
    }
}

/// The bar without a recording, and unlike the real one visible in pictures.
#[cfg(test)]
pub(super) fn open_test_bar(cx: &mut App) -> anyhow::Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(BAR[0]), px(BAR[1])),
            cx,
        ))),
        titlebar: None,
        focus: false,
        kind: WindowKind::PopUp,
        ..Default::default()
    };
    let bar = cx.open_kit_window(options, |_, cx| {
        cx.new(|cx| RecordingBar::new(
                RecordingControl::default(),
                RecordingOptions::new(RecordingFormat::Video),
                cx,
            ))
    })?;
    Ok(bar.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_is_found_on_any_display_and_the_bar_stays_visible() {
        let mut source = CapturedImage {
            desktop_layout: None,
            display_id: "1".into(),
            window_id: None,
            width: 100,
            height: 50,
            png_path: "a.png".into(),
            pixels: Arc::new(image::RgbaImage::new(1, 1)),
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: Some(app_core::DisplayGeometry {
                x: -100,
                y: 20,
                width: 100,
                height: 50,
                scale_factor: 1.5,
                rotation: 0.,
                mac_coordinates: None,
            }),
        };
        let region = app_core::PixelRegion { x: 10, y: 5, width: 70, height: 30 };
        let area = desktop_area(&source, region).unwrap();
        assert_eq!((area.x, area.y, area.width, area.height), (-90, 25, 70, 30));
        source.display_geometry = None;
        assert!(desktop_area(&source, region).is_err());

        let screen = Bounds::new(point(px(0.), px(0.)), size(px(1000.), px(800.)));
        for (y, height) in [(100., 200.), (600., 190.), (0., 800.)] {
            for x in [0., 400., 950.] {
                let area = Bounds::new(point(px(x), px(y)), size(px(50.), px(height)));
                let bar = bar_place(area, screen, BAR[0]);
                assert!(bar.left() >= screen.left() && bar.right() <= screen.right());
                assert!(bar.top() >= screen.top() && bar.bottom() <= screen.bottom());
                assert!(height == 800. || !bar.intersects(&area));
            }
        }
        assert_eq!(clock(std::time::Duration::from_secs(75)), "1:15");
        assert_eq!(file_size(1500), "2 KB");
        assert_eq!(file_size(3 * 1024 * 1024), "3.0 MB");
    }
}
