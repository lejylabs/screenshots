//! The chosen appearance. A change redraws the windows once; idle does no work.
use crate::ui::{self, Theme};
pub use crate::ui::tokens::{Palette, palette};
use app_core::{CustomTheme, ThemeColors, UiTheme};
use gpui::{App, Global, rgb};

impl Global for ActiveTheme {}
struct ActiveTheme {
    choice: UiTheme,
    palette: Palette,
    /// Colors somebody is trying out; nothing is chosen or saved yet.
    preview: Option<Palette>,
}

impl Default for ActiveTheme {
    fn default() -> Self {
        let choice = UiTheme::default();
        Self { choice, palette: palette(choice, &[]), preview: None }
    }
}

pub fn selected(cx: &App) -> UiTheme {
    cx.try_global::<ActiveTheme>().map(|theme| theme.choice).unwrap_or_default()
}
pub fn current(cx: &App) -> Palette {
    match cx.try_global::<ActiveTheme>() {
        Some(theme) => theme.preview.unwrap_or(theme.palette),
        None => ActiveTheme::default().palette,
    }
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
    Theme::apply(current(cx), font(cx), font_fallbacks(), cx);
}

/// Chooses an appearance; `own` are the themes of the user.
pub fn apply(choice: UiTheme, own: &[CustomTheme], cx: &mut App) {
    let palette = palette(choice, own);
    cx.set_global(ActiveTheme { choice, palette, preview: None });
    show(cx);
}

/// Shows colors without choosing them, until [`end_preview`] or [`apply`].
pub fn preview(colors: ThemeColors, cx: &mut App) {
    cx.default_global::<ActiveTheme>().preview = Some(Palette::from_colors(colors));
    show(cx);
}

pub fn end_preview(cx: &mut App) {
    if cx.default_global::<ActiveTheme>().preview.take().is_some() {
        show(cx);
    }
}

pub(crate) fn show(cx: &mut App) {
    #[cfg(target_os = "windows")]
    {
        app_core::apply_native_menus(current(cx).is_dark());
    }
    if cx.has_global::<UiReady>() {
        Theme::apply(current(cx), font(cx), font_fallbacks(), cx);
    } else {
        cx.refresh_windows();
    }
}

pub fn icon_color(cx: &App, id: &str) -> gpui::Hsla {
    rgb(current(cx).icon_color(id)).into()
}

/// Chinese signs look different in Chinese and Japanese; without a choice the system may take the
/// wrong ones. All other scripts are found by the system, so nothing is loaded for them.
pub fn font_fallbacks() -> Option<gpui::FontFallbacks> {
    let [windows, macos, other] = match crate::language::active() {
        app_core::Language::SimplifiedChinese => {
            ["Microsoft YaHei UI", "PingFang SC", "Noto Sans CJK SC"]
        }
        app_core::Language::Japanese => ["Yu Gothic UI", "Hiragino Sans", "Noto Sans CJK JP"],
        _ => return None,
    };
    let font = if cfg!(target_os = "windows") {
        windows
    } else if cfg!(target_os = "macos") {
        macos
    } else {
        other
    };
    Some(gpui::FontFallbacks::from_fonts(vec![font.to_owned()]))
}

pub fn ui_font(cx: &App) -> gpui::Font {
    gpui::Font {
        family: font(cx).into(),
        fallbacks: font_fallbacks(),
        ..gpui::Font::default()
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
    use crate::ui::tokens::contrast;
    fn palette(theme: UiTheme) -> Palette {
        super::palette(theme, &[])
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
        assert_eq!(p.radius, 6.);
        assert_eq!(p.panel_radius, 8.);
        assert_eq!(super::palette(UiTheme::Custom(9), &[]).background, p.background);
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

    fn assert_legible(name: &str, p: Palette) {
        for bg in [
            p.background, p.surface, p.title_bar, p.status_bar, p.control, p.hover, p.pressed,
            p.selection,
        ] {
            for fg in [p.text, p.muted] {
                assert!(contrast(fg, bg) >= 4.5, "{name}: {fg:06x} on {bg:06x}");
            }
            for fg in [p.focus, p.icon, p.accent] {
                assert!(contrast(fg, bg) >= 3., "{name}: sign {fg:06x} on {bg:06x}");
            }
        }
        for bg in [p.background, p.surface, p.title_bar] {
            for fg in [p.link, p.danger, p.warning, p.success] {
                assert!(contrast(fg, bg) >= 4.5, "{name}: {fg:06x} on {bg:06x}");
            }
        }
        for bg in [p.primary, p.primary_hover, p.primary_pressed] {
            assert!(contrast(p.primary_text, bg) >= 4.5, "{name}: primary {bg:06x}");
        }
        assert!(contrast(p.danger_text, p.danger) >= 4.5, "{name}: danger");
    }

    #[test]
    fn color_themes_are_legible_and_light_ones_are_light() {
        for theme in UiTheme::BUILT_IN {
            let name = theme.label().unwrap();
            let p = palette(*theme);
            let light = name.contains("Light") || name.contains("Latte");
            assert_eq!(p.is_dark(), !light, "{name}");
            if !matches!(theme, UiTheme::Classic | UiTheme::Dark | UiTheme::Oldschool) {
                assert_legible(name, p);
                assert_ne!(p.background, palette(UiTheme::Classic).background, "{name}");
            }
        }
    }

    #[test]
    fn no_imported_theme_makes_the_app_unreadable() {
        // Every color takes the same few values, in ever different combinations.
        let values = [0x000000, 0xffffff, 0x767676, 0x777777, 0xff0000, 0x0000ff, 0xffff00];
        let mut seed = 1u32;
        for index in 0..4000 {
            let colors = ThemeColors::from_values(std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if index % 2 == 0 { values[(seed >> 16) as usize % values.len()] } else { seed >> 8 }
            }));
            assert_legible(&format!("{colors:x?}"), Palette::from_colors(colors));
        }
    }
}
