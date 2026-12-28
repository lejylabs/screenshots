//! Design tokens: every color, distance, text size, corner and duration of the app.
//!
//! This is the only place that holds these values. They are plain numbers, so a
//! website can take them over: colors are `0xRRGGBB` (`0xRRGGBBAA` where noted),
//! sizes in `rem` count from [`text::ROOT`] and durations are milliseconds.
use app_core::UiTheme;
use gpui::{Pixels, Rems, px, rems};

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
    pub status_bar: u32,
    pub status_border: u32,
    pub window_border: u32,
    pub list_edge: u32,
    pub link: u32,
    pub link_hover: u32,
    pub danger: u32,
    pub danger_pressed: u32,
    pub danger_text: u32,
    pub warning: u32,
    pub success: u32,
    /// Track of a switch that is off.
    pub switch_off: u32,
    pub switch_thumb: u32,
    pub slider: u32,
    pub slider_thumb: u32,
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
    slider: 0xfafafa,
    slider_thumb: 0x0a0a0a,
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
    slider: 0x74ade8,
    slider_thumb: 0xdce0e5,
    progress: 0x74ade8,
    scrollbar_thumb: 0xc8ccd44c,
    scrollbar_thumb_hover: 0x363c46,
    overlay: 0x00000066,
    radius: 4.,
    panel_radius: 4.,
    window_radius: 10.,
};

pub const fn palette(theme: UiTheme) -> Palette {
    match theme {
        UiTheme::Dark => DARK,
        UiTheme::Oldschool => OLDSCHOOL,
        UiTheme::Classic => CLASSIC,
    }
}

impl Palette {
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
    pub const SLIDER_BAR: Rems = rems(0.375);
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
/// "Reduce motion" of the system switches all movement off.
pub mod motion {
    pub const FAST: u64 = 120;
    pub const NORMAL: u64 = 180;
    pub const SLOW: u64 = 280;
    pub const TOOLTIP: u64 = 150;
    pub const TOOLTIP_MOVE: u64 = 200;
    pub const DIALOG: u64 = 250;
    pub const TOAST: u64 = 400;
    pub const TOAST_EXIT: u64 = 200;
    /// How long a message stays.
    pub const TOAST_STAY: u64 = 5000;
    pub const EASE_DIALOG: [f32; 4] = [1. / 3., 0.72, 2. / 3., 1.];
    pub const EASE_TOAST: [f32; 4] = [0.25, 0.1, 0.25, 1.];
    pub const EASE_MOVE: [f32; 4] = [0.2, 0., 0., 1.];
}
