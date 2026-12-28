//! The chosen appearance. A change redraws the windows once; idle does no work.
use crate::ui::{self, Theme};
pub use crate::ui::tokens::{Palette, palette};
use app_core::UiTheme;
use gpui::{App, Global, rgb};

impl Global for ActiveTheme {}
#[derive(Default)]
struct ActiveTheme(UiTheme);

pub fn selected(cx: &App) -> UiTheme {
    cx.try_global::<ActiveTheme>()
        .map(|theme| theme.0)
        .unwrap_or_default()
}
pub fn current(cx: &App) -> Palette {
    palette(selected(cx))
}
struct UiReady;
impl Global for UiReady {}

/// Nothing of the interface exists before the first window asks for it.
pub fn init(cx: &mut App) {
    if cx.has_global::<UiReady>() {
        return;
    }
    ui::init(cx);
    cx.set_global(UiReady);
    Theme::apply(selected(cx), font(cx), cx);
}

pub fn apply(theme: UiTheme, cx: &mut App) {
    cx.set_global(ActiveTheme(theme));
    #[cfg(target_os = "windows")]
    {
        app_core::apply_native_menus(theme.is_dark());
    }
    if cx.has_global::<UiReady>() {
        Theme::apply(theme, font(cx), cx);
    } else {
        cx.refresh_windows();
    }
}

pub const APPEARANCES: [UiTheme; 3] = [UiTheme::Dark, UiTheme::Oldschool, UiTheme::Classic];

pub fn appearance_index(theme: UiTheme) -> usize {
    match theme {
        UiTheme::Dark => 0,
        UiTheme::Oldschool => 1,
        UiTheme::Classic => 2,
    }
}

pub fn appearance_at(index: usize) -> UiTheme {
    APPEARANCES.get(index).copied().unwrap_or_default()
}

pub fn icon_color(cx: &App, id: &str) -> gpui::Hsla {
    rgb(current(cx).icon_color(id)).into()
}

#[cfg(test)]
pub fn name(theme: UiTheme) -> &'static str {
    match theme {
        UiTheme::Dark => "Dark",
        UiTheme::Oldschool => "Oldschool",
        UiTheme::Classic => "Classic",
    }
}
pub fn font(cx: &App) -> &'static str {
    match selected(cx) {
        UiTheme::Oldschool => {
            if cfg!(target_os = "windows") {
                "Segoe UI"
            } else if cfg!(target_os = "macos") {
                ".SystemUIFont"
            } else {
                "Cantarell"
            }
        }
        _ => {
            if cfg!(target_os = "windows") {
                "Segoe UI"
            } else if cfg!(target_os = "macos") {
                ".SystemUIFont"
            } else {
                "Cantarell"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let c = ((color >> shift) & 255u32) as f64 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    fn contrast(a: u32, b: u32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    #[test]
    fn classic_palette_matches_one_dark_tokens() {
        let p = palette(UiTheme::Classic);
        assert!(!p.classic);
        assert!(p.workbench);
        assert!(!palette(UiTheme::Dark).workbench);
        assert!(!palette(UiTheme::Oldschool).workbench);
        assert_eq!(p.background, 0x282c33);
        assert_eq!(p.surface, 0x2f343e);
        assert_eq!(p.control, 0x2e343e);
        assert_eq!(p.hover, 0x363c46);
        assert_eq!(p.pressed, 0x454a56);
        assert_eq!(p.border, 0x464b57);
        assert_eq!(p.text, 0xdce0e5);
        assert_eq!(p.muted, 0xa9afbc);
        assert_eq!(p.accent, 0x74ade8);
        assert_eq!(p.primary, 0x74ade8);
        assert_eq!(p.focus, 0x74ade8);
        assert_eq!(p.selection, 0x293b5b);
        assert_eq!(p.selection_fill, 0x74ade83d);
        assert_eq!(p.radius, 4.);
        assert_eq!(p.panel_radius, 4.);
        assert_eq!(appearance_index(UiTheme::Classic), 2);
        assert_eq!(appearance_at(2), UiTheme::Classic);
        assert_eq!(appearance_at(99), UiTheme::Classic);
        assert_eq!(name(UiTheme::Classic), "Classic");
    }

    #[test]
    fn themes_keep_text_actions_and_focus_legible() {
        for theme in [UiTheme::Dark, UiTheme::Oldschool] {
            let p = palette(theme);
            for bg in [p.background, p.surface, p.control, p.hover, p.selection] {
                for fg in [p.text, p.muted] {
                    assert!(contrast(fg, bg) >= 4.5, "{theme:?}: {fg:x} on {bg:x}");
                }
                assert!(contrast(p.focus, bg) >= 3., "{theme:?}: focus");
                for id in [
                    "nav-library",
                    "nav-sources",
                    "sidebar-quit",
                    "nav-settings",
                    "select-region",
                ] {
                    assert!(contrast(p.icon_color(id), bg) >= 3., "{theme:?}: icon {id}");
                }
            }
            for bg in [p.primary, p.primary_hover, p.primary_pressed] {
                assert!(
                    contrast(p.primary_text, bg) >= 4.5,
                    "{theme:?}: primary action"
                );
            }
        }
        let p = palette(UiTheme::Classic);
        for bg in [p.background, p.surface, p.control] {
            for fg in [p.text, p.muted] {
                assert!(contrast(fg, bg) >= 4.5, "Classic: {fg:x} on {bg:x}");
            }
        }
        for bg in [p.background, p.surface, p.control, p.hover, p.selection] {
            assert!(contrast(p.text, bg) >= 4.5, "Classic: text on {bg:x}");
            assert!(contrast(p.focus, bg) >= 3., "Classic: focus on {bg:x}");
            assert!(contrast(p.icon, bg) >= 3., "Classic: icon on {bg:x}");
        }
        for bg in [p.primary, p.primary_hover, p.primary_pressed] {
            assert!(
                contrast(p.primary_text, bg) >= 4.5,
                "Classic: primary action {bg:x}"
            );
        }
    }
}
