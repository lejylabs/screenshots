//! Runs an extra shortcut: one task with its own output and upload choice.
use super::*;

pub(super) struct ShortcutTask {
    shortcut: app_core::CustomShortcut,
    /// True until its capture is admitted, so a refused start cannot affect a later capture.
    starting: bool,
}

#[derive(Default)]
pub(super) struct SavePlace {
    pub(super) format: Option<app_core::ImageExportFormat>,
    pub(super) folder: Option<PathBuf>,
}

impl ShortcutTask {
    pub(super) fn uploads(&self) -> bool {
        !self.starting && self.shortcut.upload
    }

    /// Where and how the picture is saved, as far as this shortcut decides it.
    pub(super) fn place(&self) -> SavePlace {
        SavePlace {
            format: self.shortcut.format,
            folder: (!self.shortcut.folder.is_empty()).then(|| (&self.shortcut.folder).into()),
        }
    }
}

impl CaptureWorkspace {
    #[cfg(target_os = "windows")]
    pub(super) fn run_extra_shortcut(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(shortcut) = self.preferences.shortcuts.get(index).cloned() {
            self.run_shortcut_task(shortcut, cx);
        }
    }

    #[cfg(target_os = "windows")]
    fn run_shortcut_task(
        &mut self,
        shortcut: app_core::CustomShortcut,
        cx: &mut Context<Self>,
    ) {
        use app_core::ShortcutAction as Action;
        if shortcut.action == Action::OpenApp {
            self.show_control(cx);
            return;
        }
        if matches!(shortcut.action, Action::RecordVideo | Action::RecordGif) && self.recording() {
            self.end_recording();
            return;
        }
        match shortcut.action {
            Action::PauseShortcuts => {
                self.toggle_shortcuts(cx);
                return;
            }
            // It has no picture, so nothing of the shortcut applies to it.
            Action::RecordSound => {
                #[cfg(target_os = "windows")]
                self.start_sound_recording(cx);
                return;
            }
            Action::Series if self.end_series(cx) => return,
            _ => {}
        }
        let busy = if shortcut.action == Action::UploadClipboard {
            self.image_input_busy()
        } else {
            self.capture_input_busy() || self.capture_waits_for_output(cx)
        };
        if busy {
            return;
        }
        let action = shortcut.action;
        let preset = shortcut.preset.clone();
        self.shortcut_task = Some(ShortcutTask { shortcut, starting: true });
        match action {
            Action::Region => self.open_overlays(OverlayMode::Fullscreen, cx),
            Action::NewScreenshot => self.select_region_to_edit(cx),
            Action::ActiveWindow => self.capture_active_window(cx),
            Action::ActiveDisplay => self.capture_active_display(cx),
            Action::PrimaryDisplay => self.capture_primary(cx),
            Action::LastRegion => self.repeat_last_region(cx),
            Action::ScreenText => self.start_screen_tool(tools::ScreenTool::Text, cx),
            Action::ScreenCode => self.start_screen_tool(tools::ScreenTool::Qr, cx),
            Action::ScreenColor => self.start_screen_tool(tools::ScreenTool::Color, cx),
            Action::ScreenMeasure => self.start_screen_tool(tools::ScreenTool::Measure, cx),
            Action::PinRegion => self.start_screen_tool(tools::ScreenTool::Pin, cx),
            Action::SeveralAreas => self.start_screen_tool(tools::ScreenTool::Areas, cx),
            Action::Scroll => self.start_screen_tool(tools::ScreenTool::Scroll, cx),
            Action::RecordVideo => self.start_screen_tool(tools::ScreenTool::Video, cx),
            Action::RecordGif => self.start_screen_tool(tools::ScreenTool::Gif, cx),
            Action::UploadClipboard => self.upload_clipboard(cx),
            Action::Series => self.start_screen_tool(tools::ScreenTool::Series, cx),
            Action::Preset => self.capture_preset(&preset, cx),
            Action::OpenApp | Action::PauseShortcuts | Action::RecordSound => {}
        }
        // Without graphics the capture starts after they are attached.
        if !self.capturing && !self.switching_graphics {
            self.shortcut_task = None;
        }
    }

    /// Takes a saved region at once, on the display with the mouse pointer.
    #[cfg(target_os = "windows")]
    fn capture_preset(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(preset) = self.region_presets.iter().find(|preset| preset.name == name) else {
            let error = "The saved region of this shortcut no longer exists. Choose another one in the settings.";
            self.screen_job_failed("Not captured", error.into(), cx);
            cx.notify();
            return;
        };
        let fits = app_core::pointer_display().filter(|(_, [width, height])| {
            preset.x.checked_add(preset.width).is_some_and(|right| right <= *width)
                && preset.y.checked_add(preset.height).is_some_and(|end| end <= *height)
        });
        let Some((display_id, _)) = fits else {
            let error = format!("“{name}” does not fit on this display");
            self.screen_job_failed("Not captured", error, cx);
            cx.notify();
            return;
        };
        let job = CaptureJob::Region {
            display_id,
            x: preset.x as i32,
            y: preset.y as i32,
            width: preset.width,
            height: preset.height,
        };
        self.apply_upload_task_default(1, cx);
        self.start_capture_task(1, vec![job], cx);
    }

    #[cfg(target_os = "windows")]
    pub(super) fn shortcuts_paused(&self) -> bool {
        self.hotkey.as_ref().is_some_and(app_core::CaptureHotkey::paused)
    }

    /// Starts or ends listening for programs that fill a display, as the settings want it.
    #[cfg(target_os = "windows")]
    pub(super) fn update_fullscreen_watch(&mut self, cx: &mut Context<Self>) {
        if self.hotkey.is_none() || self.preferences.pause_in_fullscreen == self.fullscreen_watch.is_some()
        {
            return;
        }
        if self.fullscreen_watch.take().is_some() {
            self.fullscreen_changed(false, cx);
            return;
        }
        match app_core::FullscreenWatch::start() {
            Ok(watch) => self.fullscreen_watch = Some(watch),
            Err(error) => self.settings_status = format!("Shortcuts are not paused by themselves: {error:#}"),
        }
    }

    #[cfg(target_os = "windows")]
    pub(super) fn fullscreen_changed(&mut self, fullscreen: bool, cx: &mut Context<Self>) {
        self.fullscreen_program = fullscreen;
        self.follow_fullscreen(cx);
    }

    /// Pauses only what is active, and takes back only what was paused here. A recording or series
    /// keeps the shortcuts, because the same keys end it.
    #[cfg(target_os = "windows")]
    pub(super) fn follow_fullscreen(&mut self, cx: &mut Context<Self>) {
        let fullscreen =
            self.fullscreen_program && self.recording.is_none() && self.series.is_none();
        let paused = self.shortcuts_paused();
        let ours = std::mem::take(&mut self.paused_for_fullscreen) && paused;
        if self.quitting || (if fullscreen { paused } else { !ours }) {
            self.paused_for_fullscreen = ours;
            return;
        }
        if let Err(error) = self.set_shortcuts_paused(fullscreen) {
            tracing::warn!(%error, "shortcuts did not follow a full screen program");
        }
        self.paused_for_fullscreen = fullscreen && self.shortcuts_paused();
        cx.notify();
    }

    #[cfg(target_os = "windows")]
    fn set_shortcuts_paused(&mut self, pause: bool) -> anyhow::Result<()> {
        let Some(hotkey) = &mut self.hotkey else {
            return Ok(());
        };
        let extra = &self.preferences.shortcuts;
        let result = if pause {
            hotkey.pause(|command| match command {
                app_core::CaptureCommand::Custom(index) => {
                    extra.get(usize::from(index)).is_some_and(|shortcut| {
                        shortcut.action == app_core::ShortcutAction::PauseShortcuts
                    })
                }
                _ => false,
            })
        } else {
            hotkey.resume(&self.hotkey_bindings, extra)
        };
        self.hotkey_status = hotkey.status().to_owned();
        result
    }

    /// Gives the keys to other programs, such as a game, and takes them back.
    #[cfg(target_os = "windows")]
    pub(super) fn toggle_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self.settings_loading || self.settings_saving || self.quitting {
            return;
        }
        if self.hotkey.is_none() {
            return;
        }
        // From here on the user decides, until another program fills the display.
        self.paused_for_fullscreen = false;
        self.fullscreen_program = false;
        let result = self.set_shortcuts_paused(!self.shortcuts_paused());
        let paused = self.shortcuts_paused();
        self.settings_status = match result {
            Ok(()) if paused => "Shortcuts are paused".into(),
            Ok(()) => "Shortcuts are active again".into(),
            Err(error) => format!("Shortcuts could not be changed: {error:#}"),
        };
        if self.control.is_none() {
            tools::notify("Shotlet", self.settings_status.clone(), cx);
        }
        cx.notify();
    }

    #[cfg(target_os = "windows")]
    pub(super) fn shortcut_style(&self) -> Option<app_core::ImageStyle> {
        self.shortcut_task.as_ref()?.shortcut.style
    }

    /// Background and effects of the capture that runs; `automatic` says whether they apply.
    pub(super) fn capture_style(&self) -> app_core::ImageStyle {
        self.shortcut_task
            .as_ref()
            .and_then(|task| task.shortcut.style)
            .unwrap_or(self.preferences.style)
    }

    pub(super) fn starting_shortcut_output(&self) -> Option<CaptureOutputProfile> {
        self.shortcut_task
            .as_ref()
            .filter(|task| task.starting)?
            .shortcut
            .output
    }

    /// The choice of the admitted task, for work that follows its selection.
    #[cfg(target_os = "windows")]
    pub(super) fn shortcut_output(&self) -> Option<CaptureOutputProfile> {
        self.shortcut_task.as_ref()?.shortcut.output
    }

    /// Called once per admitted capture; the task of an earlier capture ends here.
    pub(super) fn admit_shortcut_task(&mut self) {
        self.shortcut_task = self
            .shortcut_task
            .take()
            .filter(|task| task.starting)
            .map(|task| ShortcutTask {
                starting: false,
                ..task
            });
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[gpui::test]
    fn a_task_choice_applies_to_its_own_capture_only(cx: &mut gpui::TestAppContext) {
        let handle = ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, _| {
                this.output_profile = CaptureOutputProfile::SaveAndCopy;
                this.output_task_profiles[1] = None;
                this.shortcut_task = Some(ShortcutTask {
                    shortcut: app_core::CustomShortcut {
                        output: Some(CaptureOutputProfile::CopyOnly),
                        upload: true,
                        ..app_core::CustomShortcut::new(app_core::ShortcutAction::Region)
                    },
                    starting: true,
                });
                assert_eq!(
                    this.output_profile_for_task(Some(1)),
                    CaptureOutputProfile::CopyOnly
                );
                this.admit_shortcut_task();
                assert!(this.shortcut_task.as_ref().unwrap().uploads());
                assert_eq!(
                    this.output_profile_for_task(Some(1)),
                    CaptureOutputProfile::SaveAndCopy
                );
                // The next capture without a task forgets the canceled one.
                this.admit_shortcut_task();
                assert!(this.shortcut_task.is_none());
            })
            .unwrap();
    }

    #[gpui::test]
    fn a_shortcut_saves_with_its_own_format_folder_and_effects(cx: &mut gpui::TestAppContext) {
        let root = std::env::temp_dir().join(format!("shotlet-shortcut-{}", app_core::cuid2(12)));
        let (general, own) = (root.join("general"), root.join("own/deeper"));
        std::fs::create_dir_all(&general).unwrap();
        let handle = ui_tests::open_workspace(cx);
        let shot = CapturedImage {
            pixels: Arc::new(image::RgbaImage::from_pixel(100, 60, image::Rgba([9, 9, 9, 255]))),
            png_path: general.join("a.png"),
            width: 100,
            height: 60,
            desktop_layout: None,
            display_id: "shortcut-fixture".into(),
            window_id: None,
            elapsed_ms: 0,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        };
        let region = app_core::PixelRegion { x: 0, y: 0, width: 100, height: 60 };
        handle
            .update(cx, |this, _, cx| {
                this.format_catalog = format_catalog::FormatCatalog::at(root.join("formats.json"));
                this.filename_template = "Shot".into();
                this.output_directory = Some(general.clone());
                this.history_database = Some(root.join("history.sqlite3"));
                this.shortcut_task = Some(ShortcutTask {
                    shortcut: app_core::CustomShortcut {
                        format: Some(app_core::ImageExportFormat::Jpeg),
                        folder: own.to_str().unwrap().into(),
                        style: Some(app_core::ImageStyle {
                            automatic: true,
                            background: app_core::StyleBackground::Transparent,
                            ..Default::default()
                        }),
                        ..app_core::CustomShortcut::new(app_core::ShortcutAction::Region)
                    },
                    starting: false,
                });
                this.save_selection(shot.clone(), region, CaptureOutputProfile::SaveOnly, cx);
            })
            .unwrap();
        cx.run_until_parked();
        let saved = image::open(own.join("Shot.jpg")).unwrap().to_rgb8();
        assert!(saved.width() > 100, "the frame needs room");
        assert!(saved.get_pixel(0, 0).0.iter().all(|part| *part > 240), "white, not black");

        // The next one without this shortcut is saved like always.
        handle
            .update(cx, |this, _, cx| {
                assert!(this.shortcut_task.is_none());
                this.save_selection(shot, region, CaptureOutputProfile::SaveOnly, cx);
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(image::image_dimensions(general.join("Shot.png")).unwrap(), (100, 60));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[gpui::test]
    fn a_full_screen_program_pauses_only_what_the_user_left_active(cx: &mut gpui::TestAppContext) {
        let handle = ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                // No keys, so nothing is registered in the system of whoever runs the tests.
                this.hotkey_bindings = app_core::CaptureHotkeys(std::array::from_fn(|_| String::new()));
                this.preferences.shortcuts.clear();
                this.hotkey = Some(app_core::CaptureHotkey::unregistered().unwrap());
                this.settings_loading = false;
                this.settings_saving = false;

                this.fullscreen_changed(true, cx);
                assert!(this.shortcuts_paused());
                this.fullscreen_changed(false, cx);
                assert!(!this.shortcuts_paused());

                // Paused by hand stays paused.
                this.toggle_shortcuts(cx);
                this.fullscreen_changed(true, cx);
                this.fullscreen_changed(false, cx);
                assert!(this.shortcuts_paused());
                this.toggle_shortcuts(cx);

                // Taken back during the game stays active, and its end changes nothing.
                this.fullscreen_changed(true, cx);
                this.toggle_shortcuts(cx);
                assert!(!this.shortcuts_paused());
                this.fullscreen_changed(false, cx);
                assert!(!this.shortcuts_paused());

                // A recording can be ended with its keys; afterwards the game has them again.
                this.recording = Some(screen_jobs::Recording::for_test());
                this.fullscreen_changed(true, cx);
                assert!(!this.shortcuts_paused());
                this.close_recording_bar(cx);
                assert!(this.shortcuts_paused());
                this.fullscreen_changed(false, cx);
                assert!(!this.shortcuts_paused());

                // Without the setting nothing listens, and a pause of its own ends with it.
                this.preferences.pause_in_fullscreen = true;
                this.update_fullscreen_watch(cx);
                assert!(this.fullscreen_watch.is_some());
                this.fullscreen_changed(true, cx);
                this.preferences.pause_in_fullscreen = false;
                this.update_fullscreen_watch(cx);
                assert!(this.fullscreen_watch.is_none() && !this.shortcuts_paused());
            })
            .unwrap();
    }
}
