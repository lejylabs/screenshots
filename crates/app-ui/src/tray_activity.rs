//! Keeps the tray icon in step with uploads, recordings and the screen tools.
use super::*;
use app_core::TrayActivity;
use std::time::Duration;

#[derive(Default)]
pub(super) struct TrayState {
    shown: TrayActivity,
    /// Whether the hint names a new version.
    update: bool,
    /// What the menu shows; nothing before the first time and after a click on a switch, which
    /// the system flips on its own.
    menu: Option<app_core::TrayMenuState>,
    #[cfg(not(target_os = "linux"))]
    shortcuts: Option<app_core::CaptureHotkeys>,
    /// The end of the last upload, for a moment.
    ended: Option<(TrayActivity, gpui::Task<()>)>,
}

impl CaptureWorkspace {
    fn tray_activity(&self) -> TrayActivity {
        #[cfg(target_os = "windows")]
        if let Some(paused) = self.recording_paused() {
            return if paused { TrayActivity::Paused } else { TrayActivity::Recording };
        }
        if self.upload_cancel.is_some() {
            TrayActivity::uploading(self.card_uploads.latest)
        } else if self.tool_busy {
            TrayActivity::Working
        } else {
            self.tray_state.ended.as_ref().map_or(TrayActivity::Idle, |(activity, _)| *activity)
        }
    }

    /// Runs after every change of the program state, so it only compares in most cases.
    pub(super) fn update_tray(&mut self) {
        let activity = self.tray_activity();
        let update = self.updates.waiting();
        if (activity, update) != (self.tray_state.shown, self.tray_state.update) {
            self.tray_state.shown = activity;
            self.tray_state.update = update;
            self.show_tray_activity();
        }
        let menu = self.tray_menu();
        if self.tray_state.menu != Some(menu) {
            #[cfg(target_os = "windows")]
            if let Some(tray) = &self.tray {
                tray.update_menu(menu, language::tr_text);
                self.tray_state.menu = Some(menu);
            }
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if let Some(services) = &self.unix_services {
                services.update_tray_menu(menu, language::tr_text);
                self.tray_state.menu = Some(menu);
            }
        }
        #[cfg(target_os = "windows")]
        if let Some(tray) = &self.tray
            && self.tray_state.shortcuts.as_ref() != Some(&self.hotkey_bindings)
        {
            tray.show_shortcuts(&self.hotkey_bindings);
            self.tray_state.shortcuts = Some(self.hotkey_bindings.clone());
        }
        #[cfg(target_os = "macos")]
        if let Some(services) = &self.unix_services
            && self.tray_state.shortcuts.as_ref() != Some(&self.hotkey_bindings)
        {
            services.show_shortcuts(&self.hotkey_bindings);
            self.tray_state.shortcuts = Some(self.hotkey_bindings.clone());
        }
    }

    pub(super) fn tray_menu(&self) -> app_core::TrayMenuState {
        app_core::TrayMenuState {
            region: self.last_region.is_some(),
            latest: self.last_capture.is_some() || self.last_saved.is_some(),
            latest_saved: self.last_saved.is_some(),
            copies: self.output_profile.copies(),
            saves: self.output_profile.saves(),
            edits: self.output_profile == CaptureOutputProfile::AnnotateFirst,
            #[cfg(target_os = "windows")]
            recording: self.recording_paused(),
            #[cfg(not(target_os = "windows"))]
            recording: None,
            update: self.updates.waiting(),
            #[cfg(target_os = "windows")]
            shortcuts_paused: self.shortcuts_paused(),
            #[cfg(not(target_os = "windows"))]
            shortcuts_paused: false,
        }
    }

    /// Entries that work the same on every system.
    pub(super) fn run_tray_command(
        &mut self,
        command: app_core::TrayCommand,
        cx: &mut Context<Self>,
    ) {
        use app_core::TrayCommand as Tray;
        match command {
            Tray::ScreenQr => self.start_screen_tool(tools::ScreenTool::Qr, cx),
            Tray::ScreenMeasure => self.start_screen_tool(tools::ScreenTool::Measure, cx),
            Tray::PinRegion => self.start_screen_tool(tools::ScreenTool::Pin, cx),
            #[cfg(target_os = "windows")]
            Tray::StopRecording => self.end_recording(),
            #[cfg(target_os = "windows")]
            Tray::PauseRecording => self.pause_recording(cx),
            #[cfg(target_os = "windows")]
            Tray::ToggleShortcuts => {
                // The click changed the check mark already; the state decides.
                self.tray_state.menu = None;
                self.toggle_shortcuts(cx);
                self.update_tray();
            }
            Tray::EditLatest => self.open_redaction_editor(cx),
            Tray::CopyLatest => self.copy_last_capture(cx),
            Tray::UploadLatest => self.upload_latest_from_tray(cx),
            Tray::PinLatest => self.pin_latest(cx),
            Tray::RevealLatest => {
                if let Some(path) = &self.last_saved {
                    cx.reveal_path(path);
                }
            }
            Tray::ToggleCopy | Tray::ToggleSave | Tray::ToggleEditor => {
                self.tray_state.menu = None;
                let menu = self.tray_menu();
                let next = match command {
                    Tray::ToggleCopy => CaptureOutputProfile::from_switches(!menu.copies, menu.saves),
                    Tray::ToggleSave => CaptureOutputProfile::from_switches(menu.copies, !menu.saves),
                    _ if menu.edits => Some(CaptureOutputProfile::SaveAndCopy),
                    _ => Some(CaptureOutputProfile::AnnotateFirst),
                };
                if let Some(next) = next {
                    self.choose_output_profile(next, cx);
                }
            }
            Tray::Settings => {
                self.show_settings(workspace::SettingsSection::General, cx);
                self.show_control(cx);
            }
            Tray::Update => {
                self.updates.announce_again();
                self.show_control(cx);
            }
            _ => {}
        }
        cx.notify();
    }

    fn show_tray_activity(&self) {
        let activity = self.tray_state.shown;
        let hint = match activity.text() {
            Some(text) => format!("Shotlet · {}", language::tr_text(&text)),
            None if self.tray_state.update => format!("Shotlet · {}", language::tr_text("Update available")),
            None => "Shotlet".to_owned(),
        };
        #[cfg(target_os = "windows")]
        if let Some(tray) = &self.tray
            && let Err(error) = tray.show_activity(activity, &hint)
        {
            tracing::warn!(%error, "the tray icon was not changed");
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(services) = &self.unix_services {
            services.show_activity(activity, &hint);
        }
    }

    /// Menu and hint in the chosen language.
    pub(super) fn translate_tray(&self) {
        #[cfg(target_os = "windows")]
        if let Some(tray) = &self.tray {
            tray.translate(language::tr_text);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if let Some(services) = &self.unix_services {
            services.translate_tray(language::tr_text);
        }
        self.show_tray_activity();
    }

    /// Shows the end of an upload shortly; a failure stays longer. Canceling is no news.
    pub(super) fn tray_upload_ended(&mut self, uploaded: bool, cx: &mut Context<Self>) {
        self.tray_state.ended = None;
        if self.upload_cancel_requested || self.quitting {
            return;
        }
        let (activity, seconds) =
            if uploaded { (TrayActivity::Uploaded, 4) } else { (TrayActivity::Failed, 30) };
        let clear = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            this.update(cx, |this, _| {
                this.tray_state.ended = None;
                this.update_tray();
            })
            .ok();
        });
        self.tray_state.ended = Some((activity, clear));
    }
}
