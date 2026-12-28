//! The strip along the bottom of the window.
use super::{
    ActiveTheme as _,
    tokens::{space, text},
};
use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, StyleRefinement, Styled, Window,
    prelude::FluentBuilder as _,
};
use gpui_base::{StyledExt as _, h_flex};

#[derive(IntoElement, Default)]
pub struct StatusBar {
    style: StyleRefinement,
    left: Vec<AnyElement>,
    center: Vec<AnyElement>,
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

impl ParentElement for StatusBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.center.extend(elements);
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
        let (left, right) = (!self.left.is_empty(), !self.right.is_empty());
        let region = || h_flex().overflow_hidden().gap(space::X2);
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
            .when(left, |bar| bar.child(region().children(self.left)))
            .child(
                region()
                    .flex_1()
                    .when(left && right, |region| region.justify_center())
                    .when(left && !right, |region| region.justify_end())
                    .children(self.center),
            )
            .when(right, |bar| bar.child(region().children(self.right)))
    }
}
