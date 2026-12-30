//! The strip along the bottom of the window: a fixed left side, and a right side that
//! gives way when space runs out.
use super::{
    ActiveTheme as _,
    tokens::{space, text},
};
use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, StyleRefinement, Styled, Window,
};
use gpui_base::{StyledExt as _, h_flex};

#[derive(IntoElement, Default)]
pub struct StatusBar {
    style: StyleRefinement,
    left: Vec<AnyElement>,
    right: Vec<AnyElement>,
}

impl StatusBar {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn left(mut self, child: impl IntoElement) -> Self {
        self.left.push(child.into_any_element());
        self
    }

    pub fn right(mut self, child: impl IntoElement) -> Self {
        self.right.push(child.into_any_element());
        self
    }
}

impl Styled for StatusBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for StatusBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .gap(space::X2)
            .py(space::X1)
            .px(space::X2)
            .border_t_1()
            .border_color(theme.status_bar_border)
            .bg(theme.status_bar)
            .text_size(text::XS)
            .text_color(theme.muted_foreground)
            .refine_style(&self.style)
            .child(h_flex().flex_none().gap(space::X2).children(self.left))
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .justify_end()
                    .gap(space::X2)
                    .children(self.right),
            )
    }
}
