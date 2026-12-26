#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureCommand {
    Primary,
    Region,
    EditRegion,
    ActiveWindow,
    RepeatRegion,
    ActiveDisplay,
    /// Position in the saved list of extra shortcuts.
    Custom(u8),
}

impl CaptureCommand {
    /// Settings row: the six fixed shortcuts, then the extra ones.
    pub fn row(self) -> usize {
        match self {
            Self::Primary => 0,
            Self::Region => 1,
            Self::EditRegion => 2,
            Self::ActiveWindow => 3,
            Self::RepeatRegion => 4,
            Self::ActiveDisplay => 5,
            Self::Custom(index) => crate::CaptureHotkeys::LABELS.len() + usize::from(index),
        }
    }

    pub(crate) fn label(self) -> &'static str {
        crate::CaptureHotkeys::LABELS
            .get(self.row())
            .copied()
            .unwrap_or("Extra shortcut")
    }
}
