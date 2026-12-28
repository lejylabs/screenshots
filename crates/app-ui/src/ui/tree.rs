//! The two-level navigation beside the settings.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Button, Icon, IconName, Sizable as _,
    style::ThemeStyled as _,
    tokens::{motion, space, text},
};
use crate::language::tr;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, ElementId, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyDownEvent, KeyboardButton, KeyboardClickEvent, ParentElement as _, Pixels,
    RenderOnce, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    percentage, prelude::FluentBuilder as _, rems,
};
use gpui_base::{StyledExt as _, TestSupportExt as _, Transition, h_flex, transition, v_flex};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

pub(super) struct TreeItem {
    pub label: SharedString,
    pub icon: Option<Icon>,
    pub active: bool,
    /// Unfolds it once.
    pub reveal: bool,
    /// A click on the shown page folds and unfolds; on another it only unfolds.
    pub shown: bool,
    pub children: Vec<TreeItem>,
    pub on_click: OnClick,
}

#[derive(IntoElement)]
pub(super) struct Tree {
    id: &'static str,
    items: Vec<TreeItem>,
}

impl Tree {
    pub fn new(id: &'static str, items: Vec<TreeItem>) -> Self {
        Self { id, items }
    }
}

struct Focus {
    handle: FocusHandle,
    /// The row the arrow keys are on.
    row: Option<ElementId>,
    /// The row that was scrolled into view last.
    revealed: RefCell<Option<ElementId>>,
}

struct Row {
    id: ElementId,
    parent: Option<usize>,
    active: bool,
    shown: bool,
    submenu: Option<Entity<bool>>,
    expanded: bool,
    bounds: Cell<Bounds<Pixels>>,
    on_click: OnClick,
}

impl Row {
    fn activate(&self, event: &ClickEvent, window: &mut Window, cx: &mut App) {
        self.unfold(!self.shown || !self.expanded, cx);
        (self.on_click)(event, window, cx);
    }

    fn unfold(&self, open: bool, cx: &mut App) {
        if let Some(submenu) = self.submenu.as_ref().filter(|_| self.expanded != open) {
            submenu.update(cx, |state, cx| {
                *state = open;
                cx.notify();
            });
        }
    }
}

fn focus_row(focus: &Entity<Focus>, id: &ElementId, cx: &mut App) {
    if focus.read(cx).row.as_ref() != Some(id) {
        focus.update(cx, |focus, cx| {
            focus.row = Some(id.clone());
            focus.revealed.take();
            cx.notify();
        });
    }
}

fn navigate(
    event: &KeyDownEvent,
    focus: &Entity<Focus>,
    rows: &[Rc<Row>],
    window: &mut Window,
    cx: &mut App,
) {
    if !focus.read(cx).handle.is_focused(window)
        || event.keystroke.modifiers.modified()
        || window.default_prevented()
    {
        return;
    }
    let Some(ix) = current(focus, rows, cx) else { return };
    let row = &rows[ix];
    let target = match event.keystroke.key.as_str() {
        "up" => ix.checked_sub(1),
        "down" => Some(ix + 1),
        "home" => Some(0),
        "end" => Some(rows.len() - 1),
        "right" if row.expanded => Some(ix + 1),
        "right" => {
            row.unfold(true, cx);
            None
        }
        "left" if row.expanded => {
            row.unfold(false, cx);
            None
        }
        "left" => row.parent,
        key @ ("enter" | "space") => {
            if !event.is_held {
                let button =
                    if key == "enter" { KeyboardButton::Enter } else { KeyboardButton::Space };
                let click =
                    ClickEvent::Keyboard(KeyboardClickEvent { button, bounds: row.bounds.get() });
                row.activate(&click, window, cx);
            }
            None
        }
        _ => return,
    };
    window.prevent_default();
    cx.stop_propagation();
    if let Some(row) = target.and_then(|ix| rows.get(ix)) {
        focus_row(focus, &row.id, cx);
    }
}

fn current(focus: &Entity<Focus>, rows: &[Rc<Row>], cx: &App) -> Option<usize> {
    let focused = focus.read(cx).row.as_ref();
    rows.iter()
        .position(|row| Some(&row.id) == focused)
        .or_else(|| rows.iter().position(|row| row.active))
        .or((!rows.is_empty()).then_some(0))
}

/// A row with what it shows; children only while it is unfolded.
struct Entry {
    row: Rc<Row>,
    label: SharedString,
    icon: Option<Icon>,
    children: Vec<Entry>,
}

fn prepare(
    items: Vec<TreeItem>,
    id: &str,
    parent: Option<usize>,
    rows: &mut Vec<Rc<Row>>,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Entry> {
    items
        .into_iter()
        .enumerate()
        .map(|(ix, item)| {
            let id = format!("{id}-{ix}");
            let row_id = ElementId::from(SharedString::from(id.clone()));
            let submenu = (!item.children.is_empty()).then(|| {
                let state = window.use_keyed_state(row_id.clone(), cx, |_, _| false);
                if item.reveal {
                    state.update(cx, |open, _| *open = true);
                }
                state
            });
            let expanded = submenu.as_ref().is_some_and(|open| *open.read(cx));
            let row = Rc::new(Row {
                id: row_id,
                parent,
                active: item.active,
                shown: item.shown,
                submenu,
                expanded,
                bounds: Cell::default(),
                on_click: item.on_click,
            });
            let index = rows.len();
            rows.push(row.clone());
            let children = if expanded { item.children } else { Vec::new() };
            Entry {
                row,
                label: item.label,
                icon: item.icon,
                children: prepare(children, &id, Some(index), rows, window, cx),
            }
        })
        .collect()
}

impl Entry {
    fn render(
        self,
        focus: &Entity<Focus>,
        focused: Option<&ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let row = self.row;
        // The arrow turns while the row unfolds.
        let turn = row.submenu.is_some().then(|| {
            let travel = Transition::new(Duration::from_millis(motion::FAST))
                .easing(cx.theme().motion.travel.clone());
            let turn = if row.expanded { 0.25 } else { 0. };
            transition((row.id.clone(), "turn"), turn, travel, window, cx).clamp(0., 1.)
        });
        let theme = cx.theme();
        let is_focused = focused == Some(&row.id);
        let mark_focus = is_focused && window.last_input_was_keyboard();
        let hover = theme.accent.opacity(0.8);
        let line = h_flex()
            .id("sidebar-item")
            .test_support()
            .role(Role::TreeItem)
            .aria_label(self.label.clone())
            .aria_selected(row.active)
            .when(is_focused, |view| view.aria_active_descendant())
            .when(row.submenu.is_some(), |view| view.aria_expanded(row.expanded))
            .w_full()
            .h(rems(1.75))
            .flex_shrink_0()
            .p(space::X2)
            .gap_x(space::X2)
            .rounded(theme.radius)
            .text_size(text::SM)
            .map(|view| {
                if row.active {
                    view.font_medium().bg(theme.accent)
                } else {
                    view.hover(move |style| style.bg(hover))
                }
            })
            .children(self.icon)
            .child(div().flex_1().min_w_0().truncate().child(self.label.clone()))
            .when_some(turn, |view, turn| {
                let expanded = row.expanded;
                let row = row.clone();
                view.child(
                    Button::new("caret")
                        .xsmall()
                        .ghost()
                        .tab_stop(false)
                        .accessibility_label(tr(format!("Toggle {} submenu", self.label)))
                        .aria_expanded(expanded)
                        .icon(
                            Icon::new(IconName::ChevronRight)
                                .with_size(gpui::px(16.))
                                .transform(gpui::Transformation::rotate(percentage(turn))),
                        )
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            row.unfold(!expanded, cx);
                        }),
                )
            })
            .on_click({
                let (focus, row) = (focus.clone(), row.clone());
                move |event, window, cx| {
                    focus_row(&focus, &row.id, cx);
                    row.activate(event, window, cx);
                }
            })
            .when(mark_focus, |view| view.focus_mark(window, cx));
        let border = cx.theme().sidebar_border;
        let place = {
            let (focus, row) = (focus.clone(), row.clone());
            move |bounds: Vec<Bounds<Pixels>>, window: &mut Window, cx: &mut App| {
                let Some(&bounds) = bounds.first() else { return };
                row.bounds.set(bounds);
                if mark_focus {
                    let revealed = focus.read(cx).revealed.replace(Some(row.id.clone()));
                    if revealed.as_ref() != Some(&row.id) {
                        window.request_autoscroll(bounds);
                    }
                }
            }
        };
        div()
            .on_children_prepainted(place)
            .id(row.id.clone())
            .test_support()
            .w_full()
            .child(line)
            .when(row.expanded, |view| {
                view.child(
                    v_flex()
                        .id("sidebar-submenu")
                        .test_support()
                        .role(Role::Group)
                        .border_l_1()
                        .border_color(border)
                        .gap(space::X1)
                        .ml(space::X3_5)
                        .pl(space::X2_5)
                        .py(space::HALF)
                        .children(
                            self.children
                                .into_iter()
                                .map(|child| child.render(focus, focused, window, cx))
                                .collect::<Vec<_>>(),
                        ),
                )
            })
            .into_any_element()
    }
}

impl RenderOnce for Tree {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let focus = window.use_keyed_state(self.id, cx, |_, cx| Focus {
            handle: cx.focus_handle().tab_stop(true),
            row: None,
            revealed: RefCell::default(),
        });
        let mut rows = Vec::new();
        let entries = prepare(self.items, self.id, None, &mut rows, window, cx);
        let handle = focus.read(cx).handle.clone();
        let focused = handle.is_focused(window);
        if !focused {
            focus.read(cx).revealed.take();
        }
        let focused_row =
            current(&focus, &rows, cx).filter(|_| focused).map(|ix| rows[ix].id.clone());
        let entries: Vec<_> = entries
            .into_iter()
            .map(|entry| entry.render(&focus, focused_row.as_ref(), window, cx))
            .collect();
        v_flex()
            .id((self.id, 0usize))
            .test_support()
            .role(Role::Tree)
            .gap(space::X2)
            .when(!rows.is_empty() || focused, |view| view.track_focus(&handle))
            .on_key_down(move |event, window, cx| navigate(event, &focus, &rows, window, cx))
            .children(entries)
    }
}
