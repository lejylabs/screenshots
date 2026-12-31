//! The chosen appearance as colors GPUI draws with, made from [`super::tokens`].
use super::tokens::{self, Palette, alpha, motion};
use gpui::{App, Global, HighlightStyle, Hsla, Pixels, StyleRefinement, Styled as _, px, rgb, rgba};
use gpui_base::{Easing, LayoutDirection, ScrollbarMode, Spring};
use std::time::Duration;

/// Colors by their use. All of them are opaque unless noted.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Colors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub border: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    /// Chosen rows and hovered quiet buttons.
    pub accent: Hsla,
    pub button: Hsla,
    pub button_hover: Hsla,
    pub button_active: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub primary_hover: Hsla,
    pub primary_active: Hsla,
    pub group_box: Hsla,
    pub popover: Hsla,
    pub sidebar: Hsla,
    pub input: Hsla,
    /// Fill of fields and outlined buttons; lets the surface below show through.
    pub input_background: Hsla,
    pub ring: Hsla,
    pub caret: Hsla,
    pub selection: Hsla,
    pub title_bar: Hsla,
    pub title_bar_border: Hsla,
    pub status_bar: Hsla,
    pub status_bar_border: Hsla,
    pub window_border: Hsla,
    pub list_active_border: Hsla,
    pub link: Hsla,
    pub link_hover: Hsla,
    pub danger: Hsla,
    pub danger_active: Hsla,
    pub danger_foreground: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
    pub switch: Hsla,
    pub switch_thumb: Hsla,
    pub progress_bar: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
    pub overlay: Hsla,
}

impl Colors {
    fn new(p: Palette) -> Self {
        let solid = |hex: u32| Hsla::from(rgb(hex));
        let input = solid(p.border_soft);
        Self {
            background: solid(p.background),
            foreground: solid(p.text),
            border: solid(p.border),
            muted: solid(p.control),
            muted_foreground: solid(p.muted),
            accent: solid(p.selection),
            button: solid(p.control),
            button_hover: solid(p.hover),
            button_active: solid(p.pressed),
            primary: solid(p.primary),
            primary_foreground: solid(p.primary_text),
            primary_hover: solid(p.primary_hover),
            primary_active: solid(p.primary_pressed),
            group_box: solid(p.surface),
            popover: solid(p.surface),
            sidebar: solid(p.sidebar),
            input,
            input_background: input.opacity(alpha::FIELD),
            ring: solid(p.focus),
            caret: solid(p.accent),
            selection: rgba(p.text_selection).into(),
            title_bar: solid(p.title_bar),
            // No line where the side column continues the bar.
            title_bar_border: solid(if p.sidebar == p.title_bar && p.workbench { p.title_bar } else { p.border }),
            status_bar: solid(p.status_bar),
            status_bar_border: solid(if p.sidebar == p.status_bar && p.workbench { p.status_bar } else { p.status_border }),
            window_border: solid(p.window_border),
            list_active_border: solid(p.list_edge),
            link: solid(p.link),
            link_hover: solid(p.link_hover),
            danger: solid(p.danger),
            danger_active: solid(p.danger_pressed),
            danger_foreground: solid(p.danger_text),
            warning: solid(p.warning),
            success: solid(p.success),
            switch: solid(p.switch_off),
            switch_thumb: solid(p.switch_thumb),
            progress_bar: solid(p.progress),
            scrollbar_thumb: rgba(p.scrollbar_thumb).into(),
            scrollbar_thumb_hover: solid(p.scrollbar_thumb_hover),
            overlay: rgba(p.overlay).into(),
        }
    }
}

/// Curves and springs, made once and shared by all controls.
#[derive(Clone)]
pub(super) struct Motion {
    pub travel: Easing,
    /// Small state changes: check marks, rings.
    pub control: Spring,
    /// Things that travel, such as the thumb of a switch.
    pub thumb: Spring,
}

fn curve([x1, y1, x2, y2]: [f32; 4]) -> Easing {
    Easing::cubic_bezier(x1, y1, x2, y2).expect("the token curves are valid")
}

#[derive(Clone)]
#[non_exhaustive]
pub struct Theme {
    pub colors: Colors,
    pub font_family: &'static str,
    pub font_fallbacks: Option<gpui::FontFallbacks>,
    pub radius: Pixels,
    pub radius_lg: Pixels,
    pub window_radius: Pixels,
    dark: bool,
    pub(super) motion: Motion,
}

impl Global for Theme {}

impl std::ops::Deref for Theme {
    type Target = Colors;

    fn deref(&self) -> &Colors {
        &self.colors
    }
}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

impl Theme {
    /// Corners of pills and round thumbs. Appearances without corners keep them square.
    pub fn radius_full(&self) -> Pixels {
        if self.radius <= px(0.) { px(0.) } else { px(9999.) }
    }

    pub fn font(&self) -> gpui::Font {
        gpui::Font {
            family: self.font_family.into(),
            fallbacks: self.font_fallbacks.clone(),
            ..gpui::Font::default()
        }
    }

    /// Takes over an appearance, also for the text fields and scroll bars of
    /// `gpui-base`, and draws the open windows again.
    pub fn apply(
        palette: Palette,
        font_family: &'static str,
        font_fallbacks: Option<gpui::FontFallbacks>,
        cx: &mut App,
    ) {
        let theme = Self {
            colors: Colors::new(palette),
            font_family,
            font_fallbacks,
            radius: px(palette.radius),
            radius_lg: px(palette.panel_radius),
            window_radius: px(palette.window_radius),
            dark: palette.is_dark(),
            motion: Motion {
                travel: curve(motion::EASE_MOVE),
                control: Spring::new(Duration::from_millis(motion::NORMAL)),
                thumb: Spring::new(Duration::from_millis(motion::SLOW))
                    .with_damping(0.85)
                    .with_epsilon(0.1),
            },
        };
        let scrollbars = scrollbar_mode(cx);
        theme.install_base(scrollbars, cx);
        cx.set_global(theme);
        cx.refresh_windows();
    }

    fn install_base(&self, scrollbars: ScrollbarMode, cx: &mut App) {
        debug_assert!(!LayoutDirection::global(cx).is_rtl(), "the app is left to right");
        let c = &self.colors;
        let mut base = gpui_base::Theme::default();
        base.appearance = if self.dark {
            gpui_base::ThemeAppearance::Dark
        } else {
            gpui_base::ThemeAppearance::Light
        };
        let colors = &mut base.tokens.colors;
        colors.background = c.background;
        colors.foreground = c.foreground;
        colors.surface = c.popover;
        colors.surface_foreground = c.foreground;
        colors.primary = c.primary;
        colors.primary_foreground = c.primary_foreground;
        colors.secondary = c.button;
        colors.secondary_foreground = c.foreground;
        colors.muted = c.muted;
        colors.muted_foreground = c.muted_foreground;
        colors.accent = c.accent;
        colors.accent_foreground = c.foreground;
        colors.destructive = c.danger;
        colors.destructive_foreground = c.danger_foreground;
        colors.border = c.border;
        colors.input = c.input;
        colors.ring = c.ring;
        colors.selection = c.selection;
        let radius = &mut base.tokens.radius;
        radius.sm = self.radius / 2.;
        radius.md = self.radius;
        radius.lg = self.radius_lg;
        radius.xl = self.radius * 2.;
        radius.full = self.radius_full();
        base.tokens.typography.sans = self.font_family.into();
        base.tokens.typography.md.size = tokens::text::ROOT;
        let (thumb, thumb_hover, corner) =
            (c.scrollbar_thumb, c.scrollbar_thumb_hover, self.radius);
        base.scrollbar = gpui_base::ScrollbarTheme::new()
            .with_mode(scrollbars)
            .with_motion(scrollbar_motion(scrollbars))
            .with_styles(
                gpui_base::ScrollbarStyles::default()
                    .track(|style| style.bg(gpui::transparent_black()))
                    .track_hover(|style| style.bg(gpui::transparent_black()))
                    .track_active(|style| {
                        style.bg(gpui::transparent_black()).border_color(c.border)
                    })
                    .thumb(|style| style.bg(thumb).radius(corner))
                    .thumb_hover(|style| style.bg(thumb_hover).radius(corner))
                    .thumb_active(|style| style.bg(thumb_hover).radius(corner)),
            );
        base.resizable.handle = Some(c.border);
        base.resizable.active_handle = Some(c.list_active_border);
        cx.set_global(base);

        let rounded = StyleRefinement::default().rounded(self.radius);
        gpui_base::TextViewDefaults::new()
            .with_style(
                gpui_base::TextViewStyle::default()
                    .with_foreground(c.foreground)
                    .with_muted_foreground(c.muted_foreground)
                    .with_link(c.link)
                    .with_link_hover(c.link_hover)
                    .with_selection(c.selection)
                    .with_code_background(c.muted)
                    .with_border(c.border)
                    .with_code_block(rounded.clone())
                    .with_table(rounded)
                    .with_table_head(
                        StyleRefinement::default()
                            .bg(c.popover)
                            .text_color(c.muted_foreground),
                    )
                    .with_table_row_hover(c.button_hover)
                    .with_inline_code(HighlightStyle {
                        background_color: Some(c.accent),
                        ..Default::default()
                    })
                    .with_dark(self.dark),
            )
            .with_inherit_text_color(true)
            .install(cx);
    }
}

/// Follows the setting of the system for scroll bars that hide.
fn scrollbar_mode(cx: &App) -> ScrollbarMode {
    match (cx.should_auto_hide_scrollbars(), cfg!(target_os = "windows")) {
        (true, false) => ScrollbarMode::Scrolling,
        (false, true) => ScrollbarMode::Always,
        _ => ScrollbarMode::Hover,
    }
}

fn scrollbar_motion(mode: ScrollbarMode) -> gpui_base::ScrollbarMotion {
    use gpui_base::ScrollbarEntrance::{Fade, SlideAndFade};
    gpui_base::ScrollbarMotion::default()
        .with_idle(Duration::from_secs(2))
        .with_enter(Duration::from_millis(motion::SCROLLBAR))
        .with_exit(Duration::from_millis(motion::SCROLLBAR_EXIT))
        .with_expand(Duration::from_millis(motion::SCROLLBAR))
        .with_entrance(Fade)
        .with_thumb_hover_entrance(if mode == ScrollbarMode::Hover {
            SlideAndFade
        } else {
            Fade
        })
}
