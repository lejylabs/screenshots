//! Keeps the tray icon in step with uploads, recordings and the screen tools.
use super::*;
use app_core::TrayActivity;
use std::time::Duration;

#[derive(Default)]
pub(super) struct TrayState {
    shown: TrayActivity,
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
        if activity != self.tray_state.shown {
            self.tray_state.shown = activity;
            self.show_tray_activity();
        }
    }

    fn show_tray_activity(&self) {
        let activity = self.tray_state.shown;
        let hint = match activity.text() {
            Some(text) => format!("screenshots · {}", language::tr_text(&text)),
            None => "screenshots".to_owned(),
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
