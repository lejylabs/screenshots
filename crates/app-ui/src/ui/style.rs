//! Sizes, shadows and the focus mark that all controls share.
//!
//! The geometry of the focus band and the shadows is adapted from GPUI Component
//! 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _,
    tokens::{FOCUS_RING_WIDTH, alpha, text},
};
use gpui::{
    AbsoluteLength, App, BoxShadow, FocusHandle, ParentElement, Pixels, StyleRefinement,
    Styled, Window, div, hsla, px,
};
use gpui_base::StyledExt as _;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Size {
    Exact(Pixels),
    XSmall,
    Small,
    #[default]
    Medium,
}

impl From<Pixels> for Size {
    fn from(size: Pixels) -> Self {
        Self::Exact(size)
    }
}

pub trait Sizable: Sized {
    fn with_size(self, size: impl Into<Size>) -> Self;

    fn xsmall(self) -> Self {
        self.with_size(Size::XSmall)
    }

    fn small(self) -> Self {
        self.with_size(Size::Small)
    }
}

/// Black shadow layers as `(y, blur, spread)`.
pub(super) fn shadow<const N: usize>(layers: [(f32, f32, f32); N], strength: f32) -> Vec<BoxShadow> {
    let ink = hsla(0., 0., 0., alpha::SHADOW * strength.clamp(0., 1.));
    layers
        .into_iter()
        .map(|(y, blur, spread)| {
            BoxShadow::new(px(0.), px(y), ink)
                .blur_radius(px(blur))
                .spread_radius(px(spread))
        })
        .collect()
}

pub(super) fn is_focus_visible(focus: &FocusHandle, window: &Window) -> bool {
    focus.is_focused(window) && window.last_input_was_keyboard()
}

pub(super) trait ThemeStyled: Styled + Sized {
    /// Text size and line of a control.
    fn control_text(self, size: Size) -> Self {
        match size {
            Size::XSmall => self.text_size(text::XS),
            _ => self.text_size(text::SM),
        }
    }

    /// Surface of menus and small windows inside the window.
    fn popover_style(self, cx: &App) -> Self {
        let theme = cx.theme();
        let mut layers = vec![
            BoxShadow::new(px(0.), px(0.), theme.foreground.alpha(alpha::SHADOW))
                .blur_radius(px(0.))
                .spread_radius(px(1.)),
        ];
        layers.extend(shadow([(4., 3., -1.), (2., 2., -2.)], 1.));
        self.bg(theme.popover)
            .text_color(theme.foreground)
            .shadow(layers)
            .rounded(theme.radius)
    }

    /// Marks keyboard focus: the border takes the focus color and a soft band
    /// follows the corners outside of it.
    fn focus_mark(mut self, window: &Window, cx: &App) -> Self
    where
        Self: ParentElement,
    {
        let rem = window.rem_size();
        let pixels = |value: Option<AbsoluteLength>| {
            value.map(|value| value.to_pixels(rem)).unwrap_or_default()
        };
        let style = self.style();
        let widths = &style.border_widths;
        let inset = |width| -(FOCUS_RING_WIDTH + pixels(width));
        let (top, left) = (inset(widths.top), inset(widths.left));
        let (right, bottom) = (inset(widths.right), inset(widths.bottom));
        let corner = |radius| Some((pixels(radius) + FOCUS_RING_WIDTH).into());
        let radii = &style.corner_radii;
        let mut band = StyleRefinement::default();
        band.corner_radii.top_left = corner(radii.top_left);
        band.corner_radii.top_right = corner(radii.top_right);
        band.corner_radii.bottom_left = corner(radii.bottom_left);
        band.corner_radii.bottom_right = corner(radii.bottom_right);
        let ring = cx.theme().ring;
        self.border_color(ring).child(
            div()
                .flex_none()
                .absolute()
                .top(top)
                .left(left)
                .right(right)
                .bottom(bottom)
                .border(FOCUS_RING_WIDTH)
                .border_color(ring.alpha(alpha::FOCUS_RING))
                .refine_style(&band),
        )
    }
}

impl<T: Styled> ThemeStyled for T {}
