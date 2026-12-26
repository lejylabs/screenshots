//! Sidebar menus: resting on an entry opens its menu, moving on switches, leaving closes it.
//! A click or a key opens it to stay. One pending one-shot timer at most, none while idle.
use super::*;
use gpui::component::WindowExt as _;
use gpui::{Entity, FocusHandle, Subscription, Task};
use std::time::Duration;

pub(super) type Menu = gpui::component::menu::PopupMenu;
type BuildMenu =
    fn(Menu, &gpui::WeakEntity<CaptureWorkspace>, &mut Window, &mut Context<Menu>) -> Menu;

/// Long enough that crossing the sidebar opens nothing.
const OPEN_DELAY: Duration = Duration::from_millis(150);
/// Long enough to cross the gap, or cut a corner, on the way into the menu.
const CLOSE_DELAY: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Capture,
    Upload,
    Tools,
    AfterCapture,
    Destination,
}

struct Open {
    entry: Entry,
    /// Opened by click or key: only a choice, a click elsewhere or Escape closes it.
    pinned: bool,
    menu: Option<(Entity<Menu>, Subscription)>,
    /// Where typing went before the first menu opened.
    return_focus: Option<FocusHandle>,
}

#[derive(Default)]
pub(crate) struct Flyouts {
    open: Option<Open>,
    /// Entry the pointer moved onto.
    pointer: Option<Entry>,
    /// The pointer is over the window itself, not over a menu lying on top of it.
    over_window: bool,
    pending: Option<Task<()>>,
}

impl CaptureWorkspace {
    fn flyout_is_open(&self, entry: Entry) -> bool {
        self.flyouts.open.as_ref().is_some_and(|open| open.entry == entry)
    }

    #[cfg(test)]
    pub(crate) fn flyouts_closed(&self) -> bool {
        self.flyouts.open.is_none()
    }

    fn open_flyout(
        &mut self,
        entry: Entry,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flyouts.pending = None;
        if self.flyout_is_open(entry) {
            return;
        }
        let (pinned, return_focus) = match self.flyouts.open.take() {
            Some(open) => {
                // Hand focus back first, or the next menu would return it to this closed one.
                if let Some(focus) = &open.return_focus {
                    window.focus(focus, cx);
                }
                (pinned || open.pinned, open.return_focus)
            }
            None => (pinned, window.focused(cx)),
        };
        self.flyouts.open = Some(Open {
            entry,
            pinned,
            menu: None,
            return_focus,
        });
        cx.notify();
    }

    fn close_flyout(&mut self, entry: Entry, cx: &mut Context<Self>) {
        if self.flyout_is_open(entry) {
            self.flyouts.open = None;
            self.flyouts.pending = None;
            cx.notify();
        }
    }

    /// For anything that takes over the window, such as the command search.
    pub(super) fn dismiss_flyout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flyouts.pending = None;
        if let Some(open) = self.flyouts.open.take() {
            if let Some(focus) = open.return_focus {
                window.focus(&focus, cx);
            }
            cx.notify();
        }
    }

    fn flyout_pointer_moved(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        if self.flyouts.pointer == Some(entry) {
            return;
        }
        self.flyouts.pointer = Some(entry);
        self.flyouts.pending = None;
        if self.flyout_is_open(entry) {
            return;
        }
        self.flyouts.pending = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(OPEN_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                if this.flyouts.pointer == Some(entry)
                    && window.is_window_active()
                    && !window.has_active_dialog(cx)
                {
                    this.open_flyout(entry, false, window, cx);
                }
            })
            .ok();
        }));
    }

    fn flyout_pointer_left(&mut self, entry: Entry, cx: &mut Context<Self>) {
        if self.flyouts.pointer == Some(entry) {
            self.flyouts.pointer = None;
            self.flyouts.pending = None;
            self.close_flyout_soon(cx);
        }
    }

    /// False means a menu lies under the pointer, or it left the window.
    pub(super) fn flyout_over_window(&mut self, over: bool, cx: &mut Context<Self>) {
        self.flyouts.over_window = over;
        if over {
            self.close_flyout_soon(cx);
        } else {
            self.flyouts.pending = None;
        }
    }

    fn close_flyout_soon(&mut self, cx: &mut Context<Self>) {
        let flyouts = &mut self.flyouts;
        if flyouts.pointer.is_some()
            || !flyouts.over_window
            || flyouts.open.as_ref().is_none_or(|open| open.pinned)
        {
            return;
        }
        flyouts.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CLOSE_DELAY).await;
            this.update(cx, |this, cx| {
                this.flyouts.open = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// The first click on a menu that hovering opened keeps it open instead of closing it.
    fn flyout_pin(&mut self, entry: Entry) -> bool {
        match &mut self.flyouts.open {
            Some(open) if open.entry == entry && !open.pinned => {
                open.pinned = true;
                true
            }
            _ => false,
        }
    }

    pub(super) fn render_flyout(
        &self,
        id: &'static str,
        entry: Entry,
        trigger: Button,
        cx: &mut Context<Self>,
        style: impl FnOnce(Popover) -> Popover,
    ) -> gpui::Stateful<gpui::Div> {
        let popover = Popover::new(id)
            .anchor(gpui::Anchor::LeftCenter)
            .trigger(trigger)
            .open(self.flyout_is_open(entry))
            .on_open_change({
                let owner = cx.entity().downgrade();
                move |open, window, cx| {
                    owner
                        .update(cx, |this, cx| {
                            if *open {
                                this.open_flyout(entry, true, window, cx);
                            } else {
                                this.close_flyout(entry, cx);
                            }
                        })
                        .ok();
                }
            });
        div()
            .id((id, 0usize))
            .flex_none()
            .w_full()
            // Not `on_hover`: an entry that appears under a resting pointer must stay closed.
            .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, window, cx| {
                if event.pressed_button.is_none() && !cx.has_active_drag() {
                    this.flyout_pointer_moved(entry, window, cx);
                }
            }))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if !over {
                    this.flyout_pointer_left(entry, cx);
                }
            }))
            .hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
            .capture_any_mouse_down(cx.listener(
                move |this, event: &gpui::MouseDownEvent, window, cx| {
                    if event.button == gpui::MouseButton::Left
                        && this.flyouts.pointer == Some(entry)
                        && this.flyout_pin(entry)
                    {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                },
            ))
            .child(style(popover))
    }

    pub(super) fn render_menu_flyout(
        &self,
        id: &'static str,
        entry: Entry,
        trigger: Button,
        build: BuildMenu,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let owner = cx.entity().downgrade();
        self.render_flyout(id, entry, trigger, cx, move |popover| {
            popover
                .appearance(false)
                .overlay_closable(false)
                .content(move |_, window, cx| {
                    flyout_menu(&owner, entry, build, window, cx)
                        .map_or_else(|| div().into_any_element(), |menu| menu.into_any_element())
                })
        })
    }
}

/// Built when the menu first shows, dropped when it closes, so its entries are always current.
fn flyout_menu(
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    entry: Entry,
    build: BuildMenu,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<Menu>> {
    let app = owner.upgrade()?;
    let open = app.read(cx).flyouts.open.as_ref()?;
    if open.entry != entry {
        return None;
    }
    if let Some((menu, _)) = &open.menu {
        return Some(menu.clone());
    }
    let menu = Menu::build(window, cx, |menu, window, cx| {
        build(menu.min_w(px(250.)), owner, window, cx)
    });
    gpui::Focusable::focus_handle(&menu, cx).focus(window, cx);
    app.update(cx, |this, cx| {
        let closed = cx.subscribe(&menu, move |this, _, _: &gpui::DismissEvent, cx| {
            this.close_flyout(entry, cx)
        });
        if let Some(open) = &mut this.flyouts.open {
            open.menu = Some((menu.clone(), closed));
        }
    });
    Some(menu)
}
