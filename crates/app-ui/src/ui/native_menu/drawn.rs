//! The edit menu of text fields drawn by the app.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{Entry, Item};
use crate::ui::{PopupMenu, PopupMenuItem};
use gpui::{
    Context, DismissEvent, Entity, Focusable as _, IntoElement, ParentElement as _, Pixels, Point,
    Render, Subscription, Window, anchored, deferred, div, px,
};
use gpui_base::{POPUP_PRIORITY, layer_priority};

/// Draws the menu above everything else in the window.
#[derive(Default)]
pub(in crate::ui) struct FallbackMenu(Option<(Entity<PopupMenu>, Point<Pixels>, Subscription)>);

impl FallbackMenu {
    pub fn show(
        &mut self,
        entries: Vec<Entry>,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = window.focused(cx);
        let menu = PopupMenu::build(window, cx, |menu, _, _| {
            entries.into_iter().fold(menu, |menu, entry| {
                let Some(Item { label, enabled, action }) = entry else {
                    return menu.separator();
                };
                let field = field.clone();
                menu.item(PopupMenuItem::new(label).disabled(!enabled).on_click(
                    move |_, window, cx| {
                        if let Some(field) = &field {
                            field.focus(window, cx);
                            field.dispatch_action(&*action, window, cx);
                        }
                    },
                ))
            })
        });
        menu.update(cx, |menu, cx| menu.set_previous_focus(field, cx));
        menu.focus_handle(cx).focus(window, cx);
        let closed = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.0 = None;
            cx.notify();
        });
        self.0 = Some((menu, position, closed));
        cx.notify();
    }
}

impl Render for FallbackMenu {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().children(self.0.as_ref().map(|(menu, position, _)| {
            deferred(
                anchored()
                    .position(*position)
                    .snap_to_window_with_margin(px(8.))
                    .child(menu.clone()),
            )
            .with_priority(layer_priority(POPUP_PRIORITY))
        }))
    }
}
