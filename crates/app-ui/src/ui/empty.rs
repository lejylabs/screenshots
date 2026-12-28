//! What a list shows while it has no entries.
use super::{
    ActiveTheme as _, Icon,
    tokens::{space, text},
};
use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _, relative, rems,
};
use gpui_base::{StyledExt as _, v_flex};

#[derive(IntoElement)]
pub struct Empty {
    style: StyleRefinement,
    icon: Icon,
    title: SharedString,
    description: SharedString,
    children: Vec<AnyElement>,
}

impl Empty {
    pub fn new(
        icon: impl Into<Icon>,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            icon: icon.into(),
            title: title.into(),
            description: description.into(),
            children: Vec::new(),
        }
    }
}

/// Children are what the user can do about it.
impl ParentElement for Empty {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for Empty {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Empty {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let column = || v_flex().w_full().max_w(rems(24.)).min_w_0().items_center();
        v_flex()
            .w_full()
            .min_w_0()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(space::X4)
            .p(space::X6)
            .text_center()
            .text_color(theme.foreground)
            .refine_style(&self.style)
            .child(
                column()
                    .gap(space::X2)
                    .child(
                        v_flex()
                            .flex_shrink_0()
                            .items_center()
                            .justify_center()
                            .mb(space::X2)
                            .size(rems(2.))
                            .rounded(theme.radius_lg)
                            .bg(theme.muted)
                            .child(self.icon),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .min_w_0()
                            .text_size(text::SM)
                            .font_medium()
                            .whitespace_normal()
                            .child(self.title),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_size(text::SM)
                            .line_height(relative(1.625))
                            .text_color(theme.muted_foreground)
                            .whitespace_normal()
                            .child(self.description),
                    ),
            )
            .when(!self.children.is_empty(), |view| {
                view.child(
                    column().gap(space::X2_5).text_size(text::SM).children(self.children),
                )
            })
    }
}
