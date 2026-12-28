//! Menus that open with the right mouse button or Shift+F10 on an element.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{PopupMenu, root::WindowState};
use gpui::{
    AnyElement, App, Bounds, Context, DismissEvent, Element, ElementId, Entity, Focusable as _,
    GlobalElementId, Hitbox, HitboxBehavior, InspectorElementId, InteractiveElement, IntoElement,
    KeyBinding, LayoutId, LongPressEvent, MouseButton, MouseDownEvent, ParentElement, Pixels,
    Point, Position, Style, Styled, Subscription, TouchPhase, Window, actions, anchored, deferred,
    div, point, px,
};
use gpui_base::{POPUP_PRIORITY, TextSelection, layer_priority};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

actions!(menu, [ShowContextMenu]);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("shift-f10", ShowContextMenu, None)]);
}

type Build = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

pub trait ContextMenuExt: InteractiveElement + ParentElement + Styled + Sized {
    #[track_caller]
    fn context_menu(
        mut self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> ContextMenu<Self> {
        let keyboard = Rc::<RefCell<Option<Rc<Trigger>>>>::default();
        self.interactivity().on_action({
            let keyboard = keyboard.clone();
            move |_: &ShowContextMenu, window, cx| {
                let Some(trigger) = keyboard.borrow().clone() else {
                    cx.propagate();
                    return;
                };
                let bounds = trigger.hitbox.bounds;
                let at = point(bounds.left(), (bounds.bottom() - px(1.)).max(bounds.top()));
                open_menu(&trigger, at, window, cx);
            }
        });
        let caller = std::panic::Location::caller();
        let id = match &self.interactivity().element_id {
            Some(id) => ElementId::Name(format!("context-menu-{id:?}").into()),
            None => ElementId::CodeLocation(*caller),
        };
        ContextMenu {
            id,
            element: Some(self),
            build: Rc::new(build),
            keyboard,
        }
    }
}

impl<E: InteractiveElement + ParentElement + Styled> ContextMenuExt for E {}

pub struct ContextMenu<E> {
    id: ElementId,
    element: Option<E>,
    build: Build,
    keyboard: Rc<RefCell<Option<Rc<Trigger>>>>,
}

#[derive(Default)]
struct OpenMenu {
    menu: Option<(Entity<PopupMenu>, Subscription)>,
    position: Point<Pixels>,
}

type Shared = Rc<RefCell<OpenMenu>>;

/// One element whose menu can open.
struct Trigger {
    shared: Shared,
    build: Build,
    hitbox: Hitbox,
    /// An element around this one that has a menu too.
    parent: Option<Rc<Trigger>>,
}

thread_local! {
    static PAINTING: RefCell<Option<Rc<Trigger>>> = const { RefCell::new(None) };
}

fn open_menu(trigger: &Rc<Trigger>, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    WindowState::hide_tooltip(window, cx);
    // The innermost menu that is not empty opens.
    let mut candidates = vec![trigger.clone()];
    let mut parent = trigger.parent.clone();
    while let Some(trigger) = parent {
        if trigger.hitbox.is_hovered(window) {
            candidates.push(trigger.clone());
        }
        parent = trigger.parent.clone();
    }
    // A menu that was already open passes on the focus it would have given back.
    let previous_focus = window.focused(cx).and_then(|focused| {
        candidates
            .iter()
            .find_map(|trigger| {
                let shared = trigger.shared.borrow();
                let (menu, _) = shared.menu.as_ref()?;
                (menu.focus_handle(cx) == focused).then(|| menu.read(cx).previous_focus())
            })
            .unwrap_or(Some(focused))
    });
    for trigger in &candidates {
        trigger.shared.borrow_mut().menu = None;
    }
    window.defer(cx, move |window, cx| {
        let Some((shared, menu)) = candidates.into_iter().find_map(|trigger| {
            let menu = PopupMenu::build(window, cx, |menu, window, cx| {
                (trigger.build)(menu, window, cx)
            });
            (!menu.read(cx).is_empty()).then(|| (trigger.shared.clone(), menu))
        }) else {
            return;
        };
        menu.update(cx, |menu, cx| {
            menu.start_at_top();
            menu.set_previous_focus(previous_focus, cx);
        });
        menu.focus_handle(cx).focus(window, cx);
        let closing = Rc::downgrade(&shared);
        let subscription = window.subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
            // The subscription lives in the state; it must not drop while it runs.
            let closing = closing.clone();
            window.defer(cx, move |window, _| {
                if let Some(shared) = closing.upgrade() {
                    shared.borrow_mut().menu = None;
                    window.refresh();
                }
            });
        });
        *shared.borrow_mut() = OpenMenu {
            menu: Some((menu, subscription)),
            position,
        };
        window.refresh();
    });
}

/// The menu itself, drawn only by the copy of the element it was opened on.
struct DeferredMenu {
    draws: Rc<Cell<bool>>,
    menu: Entity<PopupMenu>,
    position: Point<Pixels>,
    element: Option<AnyElement>,
}

impl Element for DeferredMenu {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let style = Style {
            position: Position::Absolute,
            ..Default::default()
        };
        (window.request_layout(style, None, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if !self.draws.get() {
            return;
        }
        let size = window.bounds().size;
        // What lies below does not scroll away while the menu is open.
        let mut element = deferred(
            anchored().child(
                div()
                    .w(size.width)
                    .h(size.height)
                    .on_scroll(|_, _, cx| cx.stop_propagation())
                    .child(
                        anchored()
                            .position(self.position)
                            .snap_to_window_with_margin(px(8.))
                            .child(self.menu.clone()),
                    ),
            ),
        )
        .with_priority(layer_priority(POPUP_PRIORITY))
        .into_any_element();
        element.prepaint_as_root(bounds.origin, window.viewport_size().into(), window, cx);
        self.element = Some(element);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(element) = &mut self.element {
            element.paint(window, cx);
        }
    }
}

pub struct Frame {
    element: AnyElement,
    draws: Rc<Cell<bool>>,
    shared: Shared,
}

impl<E: ParentElement + IntoElement + 'static> Element for ContextMenu<E> {
    type RequestLayoutState = Frame;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Frame) {
        let id = id.expect("the menu has an id");
        let shared = window.with_element_state(id, |state: Option<Shared>, _| {
            let state = state.unwrap_or_default();
            (state.clone(), state)
        });
        let draws = Rc::new(Cell::new(false));
        let menu = {
            let shared = shared.borrow();
            shared.menu.as_ref().map(|(menu, _)| DeferredMenu {
                draws: draws.clone(),
                menu: menu.clone(),
                position: shared.position,
                element: None,
            })
        };
        let element = self.element.take().expect("laid out once");
        let mut element = element.children(menu).into_any_element();
        let layout = element.request_layout(window, cx);
        (layout, Frame { element, draws, shared })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        frame: &mut Frame,
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        frame.draws.set(bounds.contains(&frame.shared.borrow().position));
        frame.element.prepaint(window, cx);
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        frame: &mut Frame,
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let trigger = Rc::new(Trigger {
            shared: frame.shared.clone(),
            build: self.build.clone(),
            hitbox: hitbox.clone(),
            parent: PAINTING.with_borrow(Clone::clone),
        });
        window.on_mouse_event({
            let trigger = trigger.clone();
            move |event: &LongPressEvent, phase, window, cx| {
                if phase.bubble()
                    && event.phase == TouchPhase::Started
                    && !window.default_prevented()
                    && trigger.hitbox.is_hovered(window)
                    && !TextSelection::is_selectable_at(event.start_position, window, cx)
                {
                    window.prevent_default();
                    open_menu(&trigger, event.start_position, window, cx);
                }
            }
        });
        window.on_mouse_event({
            let trigger = trigger.clone();
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase.bubble()
                    && event.button == MouseButton::Right
                    && trigger.hitbox.is_hovered(window)
                {
                    cx.stop_propagation();
                    open_menu(&trigger, event.position, window, cx);
                }
            }
        });
        *self.keyboard.borrow_mut() = Some(trigger.clone());
        let outer = PAINTING.replace(Some(trigger));
        frame.element.paint(window, cx);
        PAINTING.set(outer);
    }
}
