//! Design tokens: every color, distance, text size, corner and duration of the app.
//!
//! This is the only place that holds these values. They are plain numbers, so a
//! website can take them over: colors are `0xRRGGBB` (`0xRRGGBBAA` where noted),
//! sizes in `rem` count from [`text::ROOT`] and durations are milliseconds.
use app_core::{CustomTheme, ThemeColors, UiTheme, mix_colors as mix};
use gpui::{Pixels, Rems, px, rems};

/// Height of the title bar of a workbench window.
pub const WORKBENCH_BAR: f32 = 36.;

/// The colors and corners of one appearance.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct Palette {
    pub classic: bool,
    /// Classic appearance: Zed-like workbench chrome (33px titlebar, tabs, status, density).
    pub workbench: bool,
    pub background: u32,
    pub surface: u32,
    pub control: u32,
    pub hover: u32,
    pub pressed: u32,
    pub border: u32,
    /// Quieter lines: fields and the edge of a side bar.
    pub border_soft: u32,
    pub text: u32,
    pub muted: u32,
    pub icon: u32,
    pub accent: u32,
    pub primary: u32,
    pub primary_hover: u32,
    pub primary_pressed: u32,
    pub primary_text: u32,
    pub focus: u32,
    pub selection: u32,
    /// With alpha.
    pub selection_fill: u32,
    /// Marked text in fields. With alpha.
    pub text_selection: u32,
    /// Selection frame and grips drawn over arbitrary screen content.
    pub capture: u32,
    pub title_bar: u32,
    /// The column of pages and tools; it may continue the title bar.
    pub sidebar: u32,
    pub status_bar: u32,
    pub status_border: u32,
    pub window_border: u32,
    pub list_edge: u32,
    /// Also the filled part of sliders.
    pub link: u32,
    pub link_hover: u32,
    pub danger: u32,
    pub danger_pressed: u32,
    pub danger_text: u32,
    pub warning: u32,
    pub success: u32,
    /// Track of a switch that is off.
    pub switch_off: u32,
    /// Also the thumb of sliders.
    pub switch_thumb: u32,
    pub progress: u32,
    /// With alpha.
    pub scrollbar_thumb: u32,
    pub scrollbar_thumb_hover: u32,
    /// Dims the window behind a dialog. With alpha.
    pub overlay: u32,
    pub radius: f32,
    pub panel_radius: f32,
    /// Corners of the window itself, where the app draws them (Linux).
    pub window_radius: f32,
}

/// Values the Dark and Oldschool appearances have in common.
const DARK: Palette = Palette {
    classic: false,
    workbench: false,
    background: 0x141414,
    surface: 0x1b1b1b,
    control: 0x252525,
    hover: 0x323232,
    pressed: 0x171717,
    border: 0x3a3a3a,
    border_soft: 0x3a3a3a,
    text: 0xededed,
    muted: 0xb0b0b0,
    icon: 0xc4c4c4,
    accent: 0xe0e0e0,
    primary: 0xdedede,
    primary_hover: 0xf2f2f2,
    primary_pressed: 0xbcbcbc,
    primary_text: 0x151515,
    focus: 0xfafafa,
    selection: 0x303030,
    selection_fill: 0xffffff33,
    text_selection: 0x303030ff,
    capture: 0x4aa8ff,
    title_bar: 0x1b1b1b,
    sidebar: 0x1b1b1b,
    status_bar: 0x171717,
    status_border: 0x262626,
    window_border: 0x262626,
    list_edge: 0x3a3a3a,
    link: 0xfafafa,
    link_hover: 0xffffff,
    danger: 0xf87171,
    danger_pressed: 0xf52c2c,
    danger_text: 0xdc2626,
    warning: 0xfacc15,
    success: 0x4ade80,
    switch_off: 0x404040,
    switch_thumb: 0x0a0a0a,
    progress: 0xf5f5f5,
    scrollbar_thumb: 0x525252e6,
    scrollbar_thumb_hover: 0x525252,
    overlay: 0x00000033,
    radius: 6.,
    panel_radius: 8.,
    window_radius: 0.,
};

const OLDSCHOOL: Palette = Palette {
    classic: true,
    background: 0x282d35,
    surface: 0x282d35,
    control: 0x353c47,
    hover: 0x404b5b,
    pressed: 0x20252c,
    border: 0x535f70,
    border_soft: 0x535f70,
    text: 0xf0f2f5,
    muted: 0xc2cad6,
    icon: 0xdce2eb,
    accent: 0x97c4ff,
    primary: 0x365f91,
    primary_hover: 0x406fa5,
    primary_pressed: 0x294a74,
    primary_text: 0xffffff,
    focus: 0xc0dbff,
    selection: 0x334e70,
    selection_fill: 0x97c4ff44,
    text_selection: 0x334e70ff,
    capture: 0x97c4ff,
    title_bar: 0x282d35,
    sidebar: 0x282d35,
    list_edge: 0x535f70,
    radius: 0.,
    panel_radius: 0.,
    ..DARK
};

/// One Dark tokens from zed-industries/zed `assets/themes/one/one.json`.
const CLASSIC: Palette = Palette {
    classic: false,
    workbench: true,
    background: 0x282c33,
    surface: 0x2f343e,
    control: 0x2e343e,
    hover: 0x363c46,
    pressed: 0x454a56,
    border: 0x464b57,
    border_soft: 0x363c46,
    text: 0xdce0e5,
    muted: 0xa9afbc,
    icon: 0xdce0e5,
    accent: 0x74ade8,
    primary: 0x74ade8,
    primary_hover: 0x85c1ff,
    primary_pressed: 0x5b9ad6,
    primary_text: 0x282c33,
    focus: 0x74ade8,
    selection: 0x293b5b,
    selection_fill: 0x74ade83d,
    text_selection: 0x74ade83d,
    capture: 0x74ade8,
    title_bar: 0x3b414d,
    sidebar: 0x2f343e,
    status_bar: 0x3b414d,
    status_border: 0x464b57,
    window_border: 0x464b57,
    list_edge: 0x74ade8,
    link: 0x74ade8,
    link_hover: 0x85c1ff,
    danger: 0xd07277,
    danger_pressed: 0xa7545a,
    danger_text: 0x282c33,
    warning: 0xdec184,
    success: 0xa1c181,
    // The off state must stay visible on panels, which share the control color.
    switch_off: 0x565c69,
    switch_thumb: 0xdce0e5,
    progress: 0x74ade8,
    scrollbar_thumb: 0xc8ccd44c,
    scrollbar_thumb_hover: 0x363c46,
    overlay: 0x00000066,
    radius: 6.,
    panel_radius: 8.,
    window_radius: 10.,
};

/// The shape of Classic, but dark throughout, in the colors of the logo: coral `#f0603a`,
/// slate `#2f343e`, ink `#23272e`. Every surface has the hue of the slate and is a small step
/// lighter than the one below: bars, background, panels, controls, hover, pressed.
const SHOTLET: Palette = Palette {
    background: 0x1b1e24,
    surface: 0x23272e,
    control: 0x2b3039,
    hover: 0x333944,
    // Dark enough that the unchanged coral of the logo stands out from it.
    pressed: 0x3d434e,
    border: 0x3a404b,
    border_soft: 0x2f343e,
    text: 0xe6e9ee,
    muted: 0xadb3bf,
    icon: 0xd3d8e0,
    accent: 0xf0603a,
    primary: 0xf0603a,
    primary_hover: 0xf4795a,
    primary_pressed: 0xe65a35,
    primary_text: 0x16191e,
    focus: 0xf0603a,
    selection: 0x452f2d,
    selection_fill: 0xf0603a3d,
    text_selection: 0xf0603a3d,
    capture: 0xf0603a,
    title_bar: 0x16191e,
    sidebar: 0x16191e,
    status_bar: 0x16191e,
    status_border: 0x2f343e,
    window_border: 0x3a404b,
    list_edge: 0xf0603a,
    // Small text needs a lighter coral on panels.
    link: 0xf58466,
    link_hover: 0xf8a48d,
    // Toward pink, so that errors do not look like the accent.
    danger: 0xf08098,
    danger_pressed: 0xd0677f,
    danger_text: 0x16191e,
    switch_off: 0x4b515d,
    switch_thumb: 0xe6e9ee,
    progress: 0xf0603a,
    scrollbar_thumb: 0xadb3bf40,
    scrollbar_thumb_hover: 0x565c69,
    overlay: 0x00000080,
    ..CLASSIC
};

/// Colors of a color theme, in the order of [`ThemeColors::KEYS`].
const fn colors(values: [u32; ThemeColors::LEN]) -> ThemeColors {
    ThemeColors::from_values(values)
}

/// The well-known color themes. Each names only its characteristic colors; [`Palette::from_colors`]
/// derives the rest and keeps texts legible.
#[rustfmt::skip]
const fn theme_colors(theme: UiTheme) -> Option<ThemeColors> {
    // Background, panels, title bar, lines, text, quiet text, accent, selection, error, warning, success.
    Some(match theme {
        UiTheme::AyuDark => colors([0x0b0e14, 0x0f131a, 0x0d1017, 0x2d3340, 0xbfbdb6, 0x8a919b, 0xe6b450, 0x273747, 0xd95757, 0xffb454, 0x7fd962]),
        UiTheme::AyuMirage => colors([0x1f2430, 0x242936, 0x1c212b, 0x3a4152, 0xcccac2, 0x9aa2b1, 0xffcc66, 0x33415e, 0xff6666, 0xffad66, 0x87d96c]),
        UiTheme::AyuLight => colors([0xfcfcfc, 0xf3f4f5, 0xe9ebed, 0xd1d5d9, 0x5c6166, 0x787b80, 0xffaa33, 0xd3e1f5, 0xe65050, 0xfa8d3e, 0x6cbf43]),
        UiTheme::CatppuccinMocha => colors([0x1e1e2e, 0x181825, 0x11111b, 0x45475a, 0xcdd6f4, 0xa6adc8, 0xcba6f7, 0x45475a, 0xf38ba8, 0xf9e2af, 0xa6e3a1]),
        UiTheme::CatppuccinLatte => colors([0xeff1f5, 0xe6e9ef, 0xdce0e8, 0xbcc0cc, 0x4c4f69, 0x6c6f85, 0x8839ef, 0xccd0da, 0xd20f39, 0xdf8e1d, 0x40a02b]),
        UiTheme::Cobalt => colors([0x193549, 0x15232d, 0x122738, 0x2a4f69, 0xffffff, 0x9fb8cc, 0xffc600, 0x1f4662, 0xff628c, 0xff9d00, 0x3ad900]),
        UiTheme::Dracula => colors([0x282a36, 0x21222c, 0x191a21, 0x44475a, 0xf8f8f2, 0xa9b1d0, 0xbd93f9, 0x44475a, 0xff5555, 0xf1fa8c, 0x50fa7b]),
        UiTheme::GitHubDark => colors([0x0d1117, 0x161b22, 0x010409, 0x30363d, 0xe6edf3, 0x8d96a0, 0x2f81f7, 0x1f3a5f, 0xf85149, 0xd29922, 0x3fb950]),
        UiTheme::GitHubLight => colors([0xffffff, 0xf6f8fa, 0xeaeef2, 0xd0d7de, 0x1f2328, 0x656d76, 0x0969da, 0xddf4ff, 0xcf222e, 0x9a6700, 0x1a7f37]),
        UiTheme::GruvboxDark => colors([0x282828, 0x32302f, 0x1d2021, 0x504945, 0xebdbb2, 0xa89984, 0xfabd2f, 0x504945, 0xfb4934, 0xfe8019, 0xb8bb26]),
        UiTheme::GruvboxLight => colors([0xfbf1c7, 0xf2e5bc, 0xebdbb2, 0xd5c4a1, 0x3c3836, 0x7c6f64, 0x076678, 0xd5c4a1, 0x9d0006, 0xb57614, 0x79740e]),
        UiTheme::Monokai => colors([0x272822, 0x1e1f1c, 0x191a17, 0x464741, 0xf8f8f2, 0xa59f85, 0xa6e22e, 0x49483e, 0xf92672, 0xe6db74, 0xa6e22e]),
        UiTheme::Nord => colors([0x2e3440, 0x3b4252, 0x272c36, 0x4c566a, 0xeceff4, 0xb4bece, 0x88c0d0, 0x434c5e, 0xbf616a, 0xebcb8b, 0xa3be8c]),
        UiTheme::OneLight => colors([0xfafafa, 0xf0f0f1, 0xe5e5e6, 0xd0d0d1, 0x383a42, 0x696c77, 0x4078f2, 0xd7e0f5, 0xe45649, 0xc18401, 0x50a14f]),
        UiTheme::SolarizedDark => colors([0x002b36, 0x073642, 0x00212b, 0x2a4f58, 0x93a1a1, 0x839496, 0x268bd2, 0x0d4a5a, 0xdc322f, 0xb58900, 0x859900]),
        UiTheme::SolarizedLight => colors([0xfdf6e3, 0xeee8d5, 0xe4ddc8, 0xd3cbb7, 0x586e75, 0x657b83, 0x268bd2, 0xd5e3e1, 0xdc322f, 0xb58900, 0x859900]),
        UiTheme::TokyoNight => colors([0x1a1b26, 0x16161e, 0x101014, 0x2f334d, 0xc0caf5, 0x9aa5ce, 0x7aa2f7, 0x283457, 0xf7768e, 0xe0af68, 0x9ece6a]),
        UiTheme::Classic | UiTheme::Shotlet | UiTheme::Dark | UiTheme::Oldschool | UiTheme::Custom(_) => return None,
    })
}

/// The colors somebody starts with who changes a built-in appearance.
pub fn starting_colors(theme: UiTheme) -> ThemeColors {
    theme_colors(theme).unwrap_or_else(|| palette(theme, &[]).theme_colors())
}

/// A theme of the user that no longer exists looks like Classic.
pub fn palette(theme: UiTheme, own: &[CustomTheme]) -> Palette {
    let own = |id| own.iter().find(|theme| theme.id == id).map(|theme| theme.colors);
    match theme {
        UiTheme::Shotlet => SHOTLET,
        UiTheme::Dark => DARK,
        UiTheme::Oldschool => OLDSCHOOL,
        UiTheme::Custom(id) => own(id).map_or(CLASSIC, Palette::from_colors),
        _ => theme_colors(theme).map_or(CLASSIC, Palette::from_colors),
    }
}

/// Contrast of two colors after WCAG, from 1 to 21.
pub fn contrast(a: u32, b: u32) -> f32 {
    let luminance = |color: u32| {
        let channel = |shift: u32| {
            let value = ((color >> shift) & 0xff) as f32 / 255.;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// Least contrast of text, and of lines and signs that carry a meaning.
const TEXT: f32 = 4.5;
const SIGN: f32 = 3.;

/// Black or white, whichever stands out more. It always reaches [`TEXT`].
fn ink(background: u32) -> u32 {
    if contrast(background, 0xffffff) >= contrast(background, 0x000000) { 0xffffff } else { 0 }
}

/// The color itself if it is good enough, otherwise moved toward `end` as little as needed.
fn moved(color: u32, end: u32, good: impl Fn(u32) -> bool) -> u32 {
    (0..20).map(|step| mix(color, end, step as f32 / 20.)).find(|color| good(*color)).unwrap_or(end)
}

impl Palette {
    /// Shape of Classic with the colors of a theme. Whatever would be hard to read becomes lighter
    /// or darker, so no theme, not even an imported one, can make the app unusable.
    pub fn from_colors(c: ThemeColors) -> Self {
        let ink_color = ink(c.background);
        // Surfaces on which neither black nor white of the background is legible move toward it.
        let calm = |color| moved(color, c.background, |color| contrast(color, ink_color) >= TEXT);
        let surface = calm(c.surface);
        let lifted = |amount| calm(mix(surface, c.text, amount));
        let (control, hover, pressed) = (lifted(0.06), lifted(0.12), lifted(0.2));
        let (title_bar, selection) = (calm(c.title_bar), calm(c.selection));
        let quiet = [c.background, surface, title_bar];
        let all = [c.background, surface, title_bar, control, hover, pressed, selection];
        let legible = |color, backgrounds: &[u32], least| {
            moved(color, ink_color, |color| {
                backgrounds.iter().all(|background| contrast(color, *background) >= least)
            })
        };
        let text = legible(c.text, &all, TEXT);
        let accent = legible(c.accent, &all, SIGN);
        let on = |fill| {
            [c.background, text].into_iter().find(|text| contrast(*text, fill) >= TEXT).unwrap_or(ink(fill))
        };
        // Away from the text on it, so that it stays legible.
        let primary_text = on(c.accent);
        let lighter = contrast(primary_text, 0) > contrast(c.accent, 0);
        let away = if lighter { 0x000000 } else { 0xffffff };
        let danger = legible(c.danger, &quiet, TEXT);
        let link = legible(c.accent, &quiet, TEXT);
        Self {
            classic: false,
            workbench: true,
            background: c.background,
            surface,
            control,
            hover,
            pressed,
            border: c.border,
            border_soft: mix(c.border, surface, 0.4),
            text,
            muted: legible(c.muted, &all, TEXT),
            icon: text,
            accent,
            primary: c.accent,
            primary_hover: mix(c.accent, away, 0.12),
            primary_pressed: mix(c.accent, away, 0.24),
            primary_text,
            focus: accent,
            selection,
            selection_fill: c.accent << 8 | 0x3d,
            text_selection: c.accent << 8 | 0x3d,
            // Also colors the chosen tool, so it has to stand out from panels.
            capture: accent,
            title_bar,
            sidebar: title_bar,
            status_bar: title_bar,
            status_border: c.border,
            window_border: c.border,
            list_edge: accent,
            link,
            link_hover: mix(link, ink_color, 0.2),
            danger,
            danger_pressed: mix(danger, ink_color, 0.2),
            danger_text: on(danger),
            warning: legible(c.warning, &quiet, TEXT),
            success: legible(c.success, &quiet, TEXT),
            switch_off: mix(surface, text, 0.35),
            switch_thumb: if ink_color == 0 { c.background } else { text },
            progress: accent,
            scrollbar_thumb: text << 8 | 0x4c,
            scrollbar_thumb_hover: mix(surface, text, 0.5),
            overlay: 0x00000066,
            ..CLASSIC
        }
    }

    fn theme_colors(self) -> ThemeColors {
        ThemeColors {
            background: self.background,
            surface: self.surface,
            title_bar: self.title_bar,
            border: self.border,
            text: self.text,
            muted: self.muted,
            accent: self.accent,
            selection: self.selection,
            danger: self.danger,
            warning: self.warning,
            success: self.success,
        }
    }

    pub fn is_dark(self) -> bool {
        ink(self.background) != 0
    }

    /// Oldschool draws its icons in color.
    pub fn icon_color(self, id: &str) -> u32 {
        if !self.classic {
            return self.icon;
        }
        match id {
            "nav-library" | "sidebar-folder" | "tool-highlight" | "tool-number" => 0xe9c86a,
            "nav-sources" | "capture-primary" | "capture-all" | "tool-pen" | "tool-ellipse" => {
                0x9bd28e
            }
            "sidebar-quit" | "tool-frame" | "tool-arrow" | "tool-line" | "tool-redact" => 0xffa69b,
            "nav-settings" | "history-more-actions" | "tool-select" => self.icon,
            _ => 0x97c4ff,
        }
    }
}

/// Distances. One step is a quarter rem (4 px).
pub mod space {
    use super::{Rems, rems};
    pub const HALF: Rems = rems(0.125);
    pub const X1: Rems = rems(0.25);
    pub const X1_5: Rems = rems(0.375);
    pub const X2: Rems = rems(0.5);
    pub const X2_5: Rems = rems(0.625);
    pub const X3: Rems = rems(0.75);
    pub const X3_5: Rems = rems(0.875);
    pub const X4: Rems = rems(1.);
    pub const X6: Rems = rems(1.5);
}

/// Text sizes. A line is 1.25 times as high as its text inside a control.
pub mod text {
    use super::{Pixels, Rems, px, rems};
    pub const ROOT: Pixels = px(16.);
    pub const XS: Rems = rems(0.75);
    pub const SM: Rems = rems(0.875);
    /// Line height of running text.
    pub const LINE: Rems = rems(1.25);
    /// Line height inside controls, as a multiple of the text size.
    pub const CONTROL_LINE: f32 = 1.25;
}

/// Heights of buttons and fields, and sizes of the small controls.
pub mod control {
    use super::{Pixels, Rems, px, rems};
    pub const XS: Rems = rems(1.25);
    pub const SM: Rems = rems(1.5);
    pub const MD: Rems = rems(2.);
    pub const SWITCH: (Pixels, Pixels) = (px(36.), px(20.));
    pub const SWITCH_THUMB: Pixels = px(16.);
    pub const SWITCH_INSET: Pixels = px(2.);
    #[cfg(target_os = "windows")]
    pub const SLIDER_BAR: Rems = rems(0.375);
    #[cfg(target_os = "windows")]
    pub const SLIDER_THUMB: Rems = rems(1.);
    pub const PROGRESS: Pixels = px(8.);
    pub const MENU_ROW: Rems = rems(1.625);
    pub const TITLE_BAR: Pixels = px(34.);
}

/// Strengths of colors laid over others.
pub mod alpha {
    /// The soft band around a control with keyboard focus.
    pub const FOCUS_RING: f32 = 0.5;
    pub const DISABLED: f32 = 0.5;
    pub const DISABLED_FILL: f32 = 0.15;
    /// Fields and outlined buttons: their border color, thinned.
    pub const FIELD: f32 = 0.3;
    pub const FIELD_HOVER: f32 = 0.5;
    pub const FIELD_PRESSED: f32 = 0.7;
    pub const GHOST_HOVER: f32 = 0.5;
    /// Text color laid over frames and tracks under the pointer.
    pub const LIFT: f32 = 0.2;
    /// The unfilled part of sliders and progress bars.
    pub const TRACK: f32 = 0.2;
    pub const SHADOW: f32 = 0.1;
}

/// Width of the soft band around a control with keyboard focus.
pub const FOCUS_RING_WIDTH: Pixels = px(3.);

/// Durations in milliseconds and the curves (`cubic-bezier`) they run on.
/// They only show where something came from; none may feel like waiting.
/// "Reduce motion" of the system switches all movement off.
pub mod motion {
    pub const NORMAL: u64 = 120;
    pub const SLOW: u64 = 180;
    pub const TOOLTIP: u64 = 100;
    pub const TOOLTIP_MOVE: u64 = 120;
    pub const DIALOG: u64 = 120;
    pub const TOAST: u64 = 180;
    pub const TOAST_EXIT: u64 = 120;
    pub const SCROLLBAR: u64 = 150;
    pub const SCROLLBAR_EXIT: u64 = 300;
    /// How long a message stays.
    pub const TOAST_STAY: u64 = 5000;
    /// A message that offers something to do.
    pub const TOAST_STAY_ACTION: u64 = 9000;
    pub const EASE_DIALOG: [f32; 4] = [1. / 3., 0.72, 2. / 3., 1.];
    pub const EASE_TOAST: [f32; 4] = [0.25, 0.1, 0.25, 1.];
    pub const EASE_MOVE: [f32; 4] = [0.2, 0., 0., 1.];
}
