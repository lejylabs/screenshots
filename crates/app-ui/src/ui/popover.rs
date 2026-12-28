//! A small window next to the control that opened it.
use super::{style::ThemeStyled as _, tokens::space};
use gpui::{
    Anchor, AnyElement, App, Context, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Styled as _, Window, prelude::FluentBuilder as _,
};
use gpui_base::{PopoverState, Selectable, v_flex};
use std::rc::Rc;

type Trigger = Box<dyn FnOnce(bool, &Window, &App) -> AnyElement>;
type OnOpenChange = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type Content = Rc<dyn Fn(&mut PopoverState, &mut Window, &mut Context<PopoverState>) -> AnyElement>;

#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    anchor: Anchor,
    open: Option<bool>,
    trigger: Option<Trigger>,
    content: Option<Content>,
    appearance: bool,
    overlay_closable: bool,
    on_open_change: Option<OnOpenChange>,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            anchor: Anchor::TopLeft,
            open: None,
            trigger: None,
            content: None,
            appearance: true,
            overlay_closable: true,
            on_open_change: None,
        }
    }

    pub fn anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    pub fn trigger<T: Selectable + IntoElement + 'static>(mut self, trigger: T) -> Self {
        self.trigger = Some(Box::new(|open, _, _| {
            let open = open || trigger.is_open();
            trigger.open(open).into_any_element()
        }));
        self
    }

    /// Leaves it to the caller whether the content shows.
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    pub fn on_open_change(
        mut self,
        callback: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_open_change = Some(Rc::new(callback));
        self
    }

    /// Content that closes itself, such as a menu, turns closing by a click outside off.
    pub fn overlay_closable(mut self, closable: bool) -> Self {
        self.overlay_closable = closable;
        self
    }

    /// Content with a surface of its own, such as a menu, turns this one off.
    pub fn appearance(mut self, appearance: bool) -> Self {
        self.appearance = appearance;
        self
    }

    pub fn content<E: IntoElement>(
        mut self,
        content: impl Fn(&mut PopoverState, &mut Window, &mut Context<PopoverState>) -> E + 'static,
    ) -> Self {
        self.content = Some(Rc::new(move |state, window, cx| {
            content(state, window, cx).into_any_element()
        }));
        self
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let appearance = self.appearance;
        let content = self.content;
        gpui_base::Popover::new(self.id)
            .anchor(self.anchor)
            .offset(window.rem_size() * 0.25)
            .overlay_closable(self.overlay_closable)
            .content(move |state, window, cx| {
                v_flex()
                    .id("content")
                    .occlude()
                    .tab_group()
                    .when(appearance, |view| view.popover_style(cx).p(space::X3))
                    .when_some(content, |view, content| view.child(content(state, window, cx)))
            })
            .when_some(self.trigger, |view, trigger| view.trigger_with(trigger))
            .when_some(self.open, |view, open| view.open(open))
            .when_some(self.on_open_change, |view, callback| {
                view.on_open_change(move |open, window, cx| callback(open, window, cx))
            })
    }
}
