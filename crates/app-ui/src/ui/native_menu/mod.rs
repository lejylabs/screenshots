//! The edit menu of text fields: the system's own on Windows and macOS, drawn by the
//! app elsewhere.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod drawn;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) use drawn::FallbackMenu;
use gpui::{Action, App, Pixels, Point, SharedString, Window};

/// `None` is a line between groups.
pub(super) type Entry = Option<Item>;

pub(super) struct Item {
    pub label: SharedString,
    pub enabled: bool,
    pub action: Box<dyn Action>,
}

pub(super) fn show(
    entries: Vec<Entry>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    #[cfg(target_os = "macos")]
    macos::show(entries, position, window, cx);
    #[cfg(target_os = "windows")]
    windows::show(entries, position, window, cx);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    if let Some(overlay) = super::root::WindowState::menu(window, cx) {
        overlay.update(cx, |overlay, cx| overlay.show(entries, position, window, cx));
    }
}
