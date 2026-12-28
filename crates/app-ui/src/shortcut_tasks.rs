//! Runs an extra shortcut: one task with its own output and upload choice.
use super::*;

pub(super) struct ShortcutTask {
    shortcut: app_core::CustomShortcut,
    /// True until its capture is admitted, so a refused start cannot affect a later capture.
    starting: bool,
}

impl ShortcutTask {
    pub(super) fn uploads(&self) -> bool {
        !self.starting && self.shortcut.upload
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
        let busy = if shortcut.action == Action::UploadClipboard {
            self.image_input_busy()
        } else {
            self.capture_input_busy() || self.capture_waits_for_output(cx)
        };
        if busy {
            return;
        }
        let action = shortcut.action;
        self.shortcut_task = Some(ShortcutTask {
            shortcut,
            starting: true,
        });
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
            Action::OpenApp => {}
        }
        // Without graphics the capture starts after they are attached.
        if !self.capturing && !self.switching_graphics {
            self.shortcut_task = None;
        }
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
                        keys: String::new(),
                        action: app_core::ShortcutAction::Region,
                        output: Some(CaptureOutputProfile::CopyOnly),
                        upload: true,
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
}
