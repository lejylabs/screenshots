//! What lies above the content of a window: dialogs, messages, tooltips and menus.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Notification,
    dialog::{self, Dialog, Layer},
    notification::NotificationList,
    tokens, tooltip,
    window_border::{WindowBorder, window_corner_radii, window_safe_insets},
};
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use super::native_menu::FallbackMenu;
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, DispatchPhase, Div, ElementId, Entity,
    FocusHandle, Global, GlobalElementId, InteractiveElement as _, IntoElement, MouseDownEvent,
    MouseMoveEvent, ParentElement as _, Pixels, Refineable as _, Render, RenderOnce, Stateful,
    StyleRefinement, Styled as _, Subscription, WeakEntity, WeakFocusHandle, Window, WindowId,
    canvas, deferred, div, prelude::FluentBuilder as _,
};
use gpui_base::{
    ElementExt as _, Root, RootPlugin, TOP_PRIORITY, TextSelection, TextSelectionScopeId,
    TooltipOverlay, motion::Presence,
};
use std::{
    cell::Cell,
    collections::HashMap,
    rc::{Rc, Weak},
};

pub(super) fn init(cx: &mut App) {
    Root::register_plugin::<Host>(cx, Host::new);
}

#[derive(Default)]
struct WindowStates(HashMap<WindowId, WeakEntity<WindowState>>);

impl Global for WindowStates {}

struct Host {
    state: Entity<WindowState>,
    _observe: Subscription,
    _release: Subscription,
}

impl Host {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| WindowState::new(window, cx));
        let id = window.window_handle().window_id();
        cx.default_global::<WindowStates>().0.insert(id, state.downgrade());
        Self {
            _observe: cx.observe(&state, |_, _, cx| cx.notify()),
            _release: cx.on_release(move |this, cx| {
                let states = &mut cx.default_global::<WindowStates>().0;
                if states.get(&id).is_some_and(|state| state.entity_id() == this.state.entity_id())
                {
                    states.remove(&id);
                }
            }),
            state,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.state.clone()
    }
}

impl RootPlugin for Host {
    fn prepare(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        WindowState::dismiss_removed_tooltip(&self.state, window, cx);
        window.set_rem_size(tokens::text::ROOT);
        let scope = self.state.read(cx).selection_scope();
        TextSelection::activate_scope(scope, window, cx);
    }

    fn style(&self, surface: &mut Stateful<Div>, window: &mut Window, cx: &mut App) {
        let theme = cx.theme();
        let radii = window_corner_radii(window, cx);
        surface.style().refine(
            &StyleRefinement::default()
                .font_family(theme.font_family)
                .bg(theme.background)
                .text_color(theme.foreground)
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .rounded_bl(radii.bottom_left)
                .rounded_br(radii.bottom_right),
        );
    }

    fn decorate(
        &self,
        surface: AnyElement,
        _: &Root,
        _: &mut Window,
        _: &mut App,
    ) -> impl IntoElement {
        WindowBorder(surface)
    }

    fn has_open_layers(&self, cx: &App) -> bool {
        let state = self.state.read(cx);
        !state.dialogs.is_empty() || !state.notifications.read(cx).is_empty()
    }
}

type BuildDialog = Rc<dyn Fn(Dialog, &mut Window, &mut App) -> Dialog>;

#[derive(Clone)]
struct ActiveDialog {
    id: usize,
    focus: FocusHandle,
    previous_focus: Option<WeakFocusHandle>,
    selection_scope: TextSelectionScopeId,
    build: BuildDialog,
    needs_focus: Rc<Cell<bool>>,
    /// Still drawn while it fades out, but no longer usable.
    closing: bool,
}

pub(super) struct WindowState {
    dialogs: Vec<ActiveDialog>,
    next_dialog: usize,
    pending_focus: Option<WeakFocusHandle>,
    notifications: Entity<NotificationList>,
    tooltip: Entity<TooltipOverlay>,
    tooltip_trigger: Option<(GlobalElementId, Weak<()>)>,
    tooltip_pressed: Option<Bounds<Pixels>>,
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    menu: Entity<FallbackMenu>,
    _focus_lost: Subscription,
}

impl WindowState {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            dialogs: Vec::new(),
            next_dialog: 0,
            pending_focus: None,
            notifications: cx.new(NotificationList::new),
            tooltip: cx.new(|_| TooltipOverlay::new().render_with(tooltip::renderer())),
            tooltip_trigger: None,
            tooltip_pressed: None,
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            menu: cx.new(|_| FallbackMenu::default()),
            _focus_lost: cx.on_focus_lost(window, Self::restore_dialog_focus),
        }
    }

    fn entity(window: &Window, cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<WindowStates>()?.0.get(&window.window_handle().window_id())?.upgrade()
    }

    pub fn update<R>(
        window: &mut Window,
        cx: &mut App,
        change: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> R,
    ) -> Option<R> {
        let state = Self::entity(window, cx)?;
        Some(state.update(cx, |state, cx| change(state, window, cx)))
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub fn menu(window: &Window, cx: &App) -> Option<Entity<FallbackMenu>> {
        Some(Self::entity(window, cx)?.read(cx).menu.clone())
    }

    // Dialogs

    fn top_dialog(&self) -> Option<usize> {
        self.dialogs.iter().rposition(|dialog| !dialog.closing)
    }

    fn selection_scope(&self) -> TextSelectionScopeId {
        self.top_dialog().map(|ix| self.dialogs[ix].selection_scope).unwrap_or_default()
    }

    /// Keeps the focus inside the open dialog when the focused element disappears.
    fn restore_dialog_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.top_dialog().filter(|_| self.pending_focus.is_none()) else {
            return;
        };
        let container = &self.dialogs[ix].focus;
        let target = window
            .focus_lost_restore_target(cx)
            .filter(|target| container.contains(target, window))
            .unwrap_or_else(|| container.clone());
        window.focus(&target, cx);
        window.defer(cx, |window, _| window.refresh());
    }

    fn open_dialog(
        &mut self,
        build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous_focus = self
            .pending_focus
            .take()
            .or_else(|| window.focused(cx).map(|focus| focus.downgrade()));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        self.dialogs.push(ActiveDialog {
            id: self.next_dialog,
            focus,
            previous_focus,
            selection_scope: TextSelectionScopeId::new(),
            build: Rc::new(build),
            needs_focus: Rc::new(Cell::new(true)),
            closing: false,
        });
        self.next_dialog += 1;
        TextSelection::clear(window, cx);
        cx.notify();
    }

    /// Starts closing the top dialog and returns what had the focus before it.
    fn begin_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<FocusHandle> {
        let ix = self.top_dialog()?;
        let dialog = &mut self.dialogs[ix];
        let previous = dialog.previous_focus.as_ref().and_then(WeakFocusHandle::upgrade);
        if cx.reduce_motion() {
            self.dialogs.remove(ix);
        } else {
            dialog.closing = true;
            if dialog.focus.contains_focused(window, cx) {
                window.blur(cx);
            }
        }
        TextSelection::clear(window, cx);
        cx.notify();
        previous
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self.begin_close(window, cx) {
            window.focus(&focus, cx);
        }
    }

    /// Gives the focus back only once the dialog is gone, so that the key or press
    /// that closed it does not reach what lies below.
    pub fn defer_close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(focus) = self.begin_close(window, cx) else {
            return;
        };
        let open = |this: &Self| this.dialogs.iter().filter(|dialog| !dialog.closing).count();
        let still_open = open(self);
        self.pending_focus = Some(focus.downgrade());
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(dialog::DURATION).await;
            this.update_in(cx, |this, window, cx| {
                if open(this) == still_open && window.focused(cx).is_none() {
                    let target = match this.top_dialog() {
                        Some(ix) if !focus.is_rendered(window) => &this.dialogs[ix].focus,
                        _ => &focus,
                    };
                    window.focus(target, cx);
                }
                this.pending_focus = None;
            })
            .ok();
        })
        .detach();
    }

    fn dialog_layer(
        state: &Entity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<impl IntoElement + use<>> {
        let dialogs = state.read(cx).dialogs.clone();
        let topmost = dialogs.iter().rposition(|dialog| !dialog.closing);
        // One dialog dims the window: the top one, or the last one on its way out.
        let dimming = topmost.or(dialogs.len().checked_sub(1))?;
        let mut depth = 0;
        let mut shown = Vec::with_capacity(dialogs.len());
        for (index, active) in dialogs.iter().enumerate() {
            let id = ElementId::NamedInteger("dialog-presence".into(), active.id as u64);
            let sample = Presence::new(id, !active.closing)
                .transition(Dialog::transition(cx))
                .sample(window, cx);
            if active.closing && !sample.should_render() {
                Self::schedule_removal(state, active.id, window, cx);
                continue;
            }
            let layer = Layer {
                id: active.id,
                index,
                depth,
                topmost: topmost == Some(index),
                closing: active.closing,
                visibility: sample.progress.clamp(0., 1.),
                dims_window: index == dimming,
                focus: active.focus.clone(),
                selection_scope: active.selection_scope,
            };
            depth += usize::from(!active.closing);
            let dialog = (active.build)(Dialog::new(layer), window, cx);
            if !active.closing && active.needs_focus.replace(false) {
                Self::schedule_initial_focus(active.focus.clone(), window, cx);
            }
            shown.push(div().id(("dialog-instance", active.id)).child(dialog));
        }
        if shown.is_empty() {
            return None;
        }
        let closing: Vec<_> = dialogs
            .iter()
            .filter(|dialog| dialog.closing)
            .map(|dialog| dialog.focus.clone())
            .collect();
        Some(div().debug_selector(|| "dialog-layer".into()).children(shown).when(
            !closing.is_empty(),
            |layer| {
                layer.on_prepaint(move |_, window, cx| Self::leave_closing(&closing, window, cx))
            },
        ))
    }

    /// Moves the focus on when it ended up in a dialog that is closing.
    fn leave_closing(closing: &[FocusHandle], window: &mut Window, cx: &mut App) {
        let mut visited = Vec::new();
        while closing.iter().any(|dialog| dialog.contains_focused(window, cx)) {
            let focused = window.focused(cx);
            if visited.contains(&focused) {
                window.blur(cx);
                break;
            }
            visited.push(focused);
            if window.modifiers().shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
        }
    }

    /// Focuses the first control of a new dialog, unless something else already is.
    fn schedule_initial_focus(container: FocusHandle, window: &mut Window, cx: &mut App) {
        window.defer(cx, move |window, cx| {
            if !container.is_focused(window) {
                return;
            }
            let mut visited = Vec::new();
            window.focus_next(cx);
            while !container.contains_focused(window, cx) {
                let focused = window.focused(cx);
                if visited.contains(&focused) {
                    container.focus(window, cx);
                    break;
                }
                visited.push(focused);
                window.focus_next(cx);
            }
        });
    }

    fn schedule_removal(state: &Entity<Self>, id: usize, window: &mut Window, cx: &mut App) {
        let state = state.clone();
        window.defer(cx, move |_, cx| {
            state.update(cx, |state, cx| {
                state.dialogs.retain(|dialog| !(dialog.closing && dialog.id == id));
                cx.notify();
            });
        });
    }

    // Tooltips

    pub fn tooltip_overlay_for_trigger(
        trigger: &GlobalElementId,
        lifetime: Weak<()>,
        hovered: bool,
        window: &Window,
        cx: &mut App,
    ) -> Option<Entity<TooltipOverlay>> {
        Self::entity(window, cx)?.update(cx, |state, _| {
            if hovered {
                state.tooltip_trigger = Some((trigger.clone(), lifetime));
            } else if state.tooltip_trigger.as_ref().is_some_and(|(id, _)| id == trigger) {
                state.tooltip_trigger = None;
            } else {
                return None;
            }
            Some(state.tooltip.clone())
        })
    }

    pub fn hide_tooltip(window: &Window, cx: &mut App) {
        if let Some(state) = Self::entity(window, cx) {
            let overlay = state.read(cx).tooltip.clone();
            overlay.update(cx, |overlay, cx| overlay.hide(cx));
        }
    }

    /// Hides the tooltip of an element that is no longer drawn.
    fn dismiss_removed_tooltip(state: &Entity<Self>, window: &mut Window, cx: &mut App) {
        if state.read(cx).tooltip_trigger.is_none() {
            return;
        }
        let state = state.downgrade();
        window.defer(cx, move |_, cx| {
            state
                .update(cx, |state, cx| {
                    let removed = state
                        .tooltip_trigger
                        .as_ref()
                        .is_some_and(|(_, lifetime)| lifetime.strong_count() == 0);
                    if removed {
                        state.tooltip_trigger = None;
                        state.tooltip.update(cx, |overlay, cx| overlay.hide(cx));
                    }
                })
                .ok();
        });
    }

    /// A pressed element does not explain itself again until the pointer left it.
    pub fn press_tooltip_trigger(bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        Self::update(window, cx, |state, _, _| state.tooltip_pressed = Some(bounds));
    }

    pub fn is_tooltip_trigger_pressed(bounds: Bounds<Pixels>, window: &Window, cx: &App) -> bool {
        Self::entity(window, cx)
            .is_some_and(|state| state.read(cx).tooltip_pressed == Some(bounds))
    }

    fn tooltip_listener(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let moved = cx.weak_entity();
        let pressed = moved.clone();
        canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    let Some(state) = moved.upgrade().filter(|_| phase == DispatchPhase::Capture)
                    else {
                        return;
                    };
                    let left = state
                        .read(cx)
                        .tooltip_pressed
                        .is_some_and(|bounds| !bounds.contains(&event.position));
                    if left {
                        state.update(cx, |state, _| state.tooltip_pressed = None);
                    }
                });
                window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                    let Some(state) = pressed.upgrade().filter(|_| phase == DispatchPhase::Capture)
                    else {
                        return;
                    };
                    let overlay = state.read(cx).tooltip.clone();
                    overlay.update(cx, |overlay, cx| overlay.hide(cx));
                });
            },
        )
    }
}

impl Render for WindowState {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let layers = div()
            .absolute()
            .inset_0()
            .child(Layers(cx.entity()))
            .child(self.tooltip.clone())
            .child(self.tooltip_listener(cx));
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let layers = layers.child(self.menu.clone());
        layers
    }
}

/// Builds the dialogs outside the borrow of the state, which they may use.
#[derive(IntoElement)]
struct Layers(Entity<WindowState>);

impl RenderOnce for Layers {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let insets = window_safe_insets(window);
        let notifications = self.0.read(cx).notifications.clone();
        div()
            .absolute()
            .inset_0()
            .debug_selector(|| "root-layers".into())
            .children(WindowState::dialog_layer(&self.0, window, cx))
            .child(
                deferred(
                    div()
                        .absolute()
                        .top(insets.top)
                        .right(insets.right)
                        .bottom(insets.bottom)
                        .left(insets.left)
                        .child(notifications),
                )
                .with_priority(TOP_PRIORITY),
            )
    }
}

/// Dialogs and messages of a window. Without a [`Root`] these do nothing.
pub trait WindowExt {
    fn open_dialog(
        &mut self,
        cx: &mut App,
        build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
    );
    fn has_active_dialog(&mut self, cx: &mut App) -> bool;
    fn close_dialog(&mut self, cx: &mut App);
    fn push_notification(&mut self, notification: Notification, cx: &mut App);
}

impl WindowExt for Window {
    fn open_dialog(
        &mut self,
        cx: &mut App,
        build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
    ) {
        WindowState::update(self, cx, |state, window, cx| state.open_dialog(build, window, cx));
    }

    fn has_active_dialog(&mut self, cx: &mut App) -> bool {
        WindowState::entity(self, cx).is_some_and(|state| state.read(cx).top_dialog().is_some())
    }

    fn close_dialog(&mut self, cx: &mut App) {
        WindowState::update(self, cx, |state, window, cx| state.close_dialog(window, cx));
    }

    fn push_notification(&mut self, notification: Notification, cx: &mut App) {
        WindowState::update(self, cx, |state, window, cx| {
            state.notifications.update(cx, |list, cx| list.push(notification, window, cx));
            cx.notify();
        });
    }
}
