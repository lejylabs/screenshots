//! The tray menu: one description that every system shows in its own way.
use crate::TrayCommand;

pub(crate) enum Row {
    Entry(TrayCommand, &'static str),
    Check(TrayCommand, &'static str),
    Menu(&'static str, &'static [Row]),
    Separator,
}
use Row::{Check, Entry, Menu, Separator};

/// The first entry does what a click on the icon does.
pub(crate) const MENU: &[Row] = &[
    Entry(TrayCommand::EditRegion, "New screenshot"),
    Entry(TrayCommand::Region, "Region"),
    Menu(
        "More captures",
        &[
            Entry(TrayCommand::Capture, "Primary display"),
            Entry(TrayCommand::ActiveWindow, "Active window, delayed"),
            Entry(TrayCommand::ActiveDisplay, "Active display, delayed"),
            Entry(TrayCommand::RepeatRegion, "Last region again"),
            #[cfg(target_os = "windows")]
            Entry(TrayCommand::Scroll, "Scrolling capture"),
        ],
    ),
    Separator,
    // Only Windows can record an area so far.
    #[cfg(target_os = "windows")]
    Entry(TrayCommand::RecordVideo, "Record video"),
    #[cfg(target_os = "windows")]
    Entry(TrayCommand::RecordGif, "Record GIF"),
    #[cfg(target_os = "windows")]
    Entry(TrayCommand::RecordSound, "Record sound only"),
    Menu(
        "Screen tools",
        &[
            Entry(TrayCommand::ScreenText, "Copy text from screen"),
            Entry(TrayCommand::ScreenQr, "Read QR code from screen"),
            Entry(TrayCommand::ScreenColor, "Copy a color"),
            Entry(TrayCommand::ScreenMeasure, "Measure in pixels"),
            Entry(TrayCommand::PinRegion, "Pin a region to the screen"),
        ],
    ),
    Separator,
    Menu(
        "Latest screenshot",
        &[
            Entry(TrayCommand::EditLatest, "Edit"),
            Entry(TrayCommand::CopyLatest, "Copy"),
            Entry(TrayCommand::UploadLatest, "Upload"),
            Entry(TrayCommand::PinLatest, "Pin to the screen"),
            Entry(TrayCommand::RevealLatest, "Show in folder"),
        ],
    ),
    Menu(
        "After capture",
        &[
            Check(TrayCommand::ToggleCopy, "Copy to clipboard"),
            Check(TrayCommand::ToggleSave, "Save to folder"),
            Separator,
            Check(TrayCommand::ToggleEditor, "Open the editor first"),
        ],
    ),
    #[cfg(target_os = "windows")]
    Check(TrayCommand::ToggleShortcuts, "Pause shortcuts"),
    Separator,
    Entry(TrayCommand::Show, "Open Shotlet"),
    Entry(TrayCommand::OpenFolder, "Open screenshot folder"),
    Entry(TrayCommand::Settings, "Settings"),
    // Only shown while there is one.
    Entry(TrayCommand::Update, "Update available"),
    Separator,
    Entry(TrayCommand::Quit, "Quit"),
];

/// What decides which entries can be used and which are checked.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct TrayMenuState {
    /// A region that can be captured again.
    pub region: bool,
    /// A latest screenshot, in memory or as a file.
    pub latest: bool,
    /// The latest screenshot is a file.
    pub latest_saved: bool,
    pub copies: bool,
    pub saves: bool,
    pub edits: bool,
    /// Whether a running recording is paused.
    pub recording: Option<bool>,
    /// A new version waits for a decision.
    pub update: bool,
    /// The global shortcuts are paused.
    #[serde(default)]
    pub shortcuts_paused: bool,
}

impl TrayMenuState {
    pub(crate) fn visible(self, command: TrayCommand) -> bool {
        command != TrayCommand::Update || self.update
    }

    pub(crate) fn enabled(self, command: TrayCommand) -> bool {
        match command {
            TrayCommand::EditLatest
            | TrayCommand::CopyLatest
            | TrayCommand::UploadLatest
            | TrayCommand::PinLatest => self.latest,
            TrayCommand::RevealLatest => self.latest_saved,
            // One of the two has to stay on.
            TrayCommand::ToggleCopy => !self.edits && (self.saves || !self.copies),
            TrayCommand::ToggleSave => !self.edits && (self.copies || !self.saves),
            TrayCommand::ToggleEditor
            | TrayCommand::ToggleShortcuts
            | TrayCommand::OpenFolder
            | TrayCommand::Show
            | TrayCommand::Settings
            | TrayCommand::Update
            | TrayCommand::Quit => true,
            TrayCommand::StopRecording | TrayCommand::PauseRecording => self.recording.is_some(),
            TrayCommand::RepeatRegion => self.region && self.recording.is_none(),
            _ => self.recording.is_none(),
        }
    }

    pub(crate) fn checked(self, command: TrayCommand) -> bool {
        match command {
            TrayCommand::ToggleCopy => self.copies,
            TrayCommand::ToggleSave => self.saves,
            TrayCommand::ToggleEditor => self.edits,
            TrayCommand::ToggleShortcuts => self.shortcuts_paused,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_follow_the_state_of_the_program() {
        let mut state = TrayMenuState { copies: true, saves: true, ..Default::default() };
        assert!(state.enabled(TrayCommand::EditRegion) && state.enabled(TrayCommand::Quit));
        assert!(!state.enabled(TrayCommand::RepeatRegion) && !state.enabled(TrayCommand::CopyLatest));
        assert!(state.enabled(TrayCommand::ToggleCopy) && state.enabled(TrayCommand::ToggleSave));
        state.saves = false;
        assert!(!state.enabled(TrayCommand::ToggleCopy), "nothing would be left to do with a capture");
        assert!(state.enabled(TrayCommand::ToggleSave));
        state.latest = true;
        assert!(state.enabled(TrayCommand::CopyLatest) && !state.enabled(TrayCommand::RevealLatest));
        state.recording = Some(false);
        assert!(!state.enabled(TrayCommand::EditRegion) && !state.enabled(TrayCommand::RecordVideo));
        assert!(state.enabled(TrayCommand::StopRecording) && state.enabled(TrayCommand::Show));
        assert!(!state.visible(TrayCommand::Update) && state.visible(TrayCommand::Show));
        state.update = true;
        assert!(state.visible(TrayCommand::Update));
    }

    #[test]
    fn every_command_is_listed_once_and_no_menu_is_nested_twice() {
        fn collect(rows: &[Row], depth: usize, found: &mut Vec<TrayCommand>) {
            assert!(depth < 2);
            for row in rows {
                match row {
                    Entry(command, _) | Check(command, _) => found.push(*command),
                    Menu(_, rows) => collect(rows, depth + 1, found),
                    Separator => {}
                }
            }
        }
        let mut found = Vec::new();
        collect(MENU, 0, &mut found);
        for (index, command) in found.iter().enumerate() {
            assert!(!found[..index].contains(command), "{command:?}");
        }
    }
}
