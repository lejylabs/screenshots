//! Menus drawn inside the window, with submenus and full keyboard control.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Button, Icon, IconName, Popover, Sizable as _,
    scroll::scrollbar,
    style::ThemeStyled as _,
    tokens::{control, space, text},
};
use gpui::{
    Anchor, AnyElement, App, AppContext as _, AvailableSpace, Bounds, ClickEvent, Context,
    DismissEvent, Div, Edges, ElementId, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyBinding, MouseButton, MouseDownEvent, ParentElement as _,
    Pixels, Render, RenderOnce, Role, ScrollHandle, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Toggled, WeakEntity, Window, anchored, canvas,
    deferred, div, prelude::FluentBuilder as _, px, rems,
};
use gpui_base::{
    A11yDisabledExt as _, ElementExt as _, POPUP_PRIORITY, TestSupportExt as _,
    actions::{Cancel, Confirm, SelectDown, SelectLeft, SelectRight, SelectUp},
    h_flex, layer_priority, v_flex,
};
use std::rc::Rc;

const CONTEXT: &str = "PopupMenu";
/// Longer menus scroll.
const MAX_ROWS: usize = 20;
/// Frames to wait for the rows of a long menu to be laid out.
const SCROLL_TO_CHECKED_FRAMES: u8 = 4;
const EDGE: Pixels = px(4.);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
        KeyBinding::new("left", SelectLeft, Some(CONTEXT)),
        KeyBinding::new("right", SelectRight, Some(CONTEXT)),
    ]);
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

enum Content {
    Text(SharedString),
    Drawn(Draw),
}

/// One choice in a menu.
pub struct PopupMenuItem {
    icon: Option<Icon>,
    content: Content,
    disabled: bool,
    checked: bool,
    on_click: Option<OnClick>,
}

impl PopupMenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self::with(Content::Text(label.into()))
    }

    /// An item that draws itself and names itself for screen readers.
    pub fn element<E: IntoElement>(
        build: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self::with(Content::Drawn(Box::new(move |window, cx| {
            build(window, cx).into_any_element()
        })))
    }

    fn with(content: Content) -> Self {
        Self {
            icon: None,
            content,
            disabled: false,
            checked: false,
            on_click: None,
        }
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

enum Row {
    Separator,
    Label(SharedString),
    Item(PopupMenuItem),
    Submenu {
        icon: Option<Icon>,
        label: SharedString,
        menu: Entity<PopupMenu>,
    },
}

impl Row {
    fn is_enabled(&self) -> bool {
        match self {
            Self::Item(item) => !item.disabled,
            Self::Submenu { .. } => true,
            Self::Separator | Self::Label(_) => false,
        }
    }

    fn is_choice(&self) -> bool {
        matches!(self, Self::Item(_) | Self::Submenu { .. })
    }

    fn is_checked(&self) -> bool {
        matches!(self, Self::Item(item) if item.checked)
    }

    fn has_icon(&self) -> bool {
        match self {
            Self::Item(item) => item.icon.is_some() || item.checked,
            Self::Submenu { icon, .. } => icon.is_some(),
            Self::Separator | Self::Label(_) => false,
        }
    }
}

pub struct PopupMenu {
    focus: FocusHandle,
    rows: Vec<Row>,
    selected: Option<usize>,
    min_width: Option<Pixels>,
    label: Option<SharedString>,
    parent: Option<WeakEntity<Self>>,
    previous_focus: Option<FocusHandle>,
    bounds: Bounds<Pixels>,
    /// There was no room right of the parent menu.
    left_of_parent: bool,
    level: usize,
    scroll: ScrollHandle,
    scroll_to_checked: u8,
}

impl PopupMenu {
    pub fn build(
        window: &mut Window,
        cx: &mut App,
        build: impl FnOnce(Self, &mut Window, &mut Context<Self>) -> Self,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let menu = Self {
                focus: cx.focus_handle(),
                rows: Vec::new(),
                selected: None,
                min_width: None,
                label: None,
                parent: None,
                previous_focus: None,
                bounds: Bounds::default(),
                left_of_parent: false,
                level: 0,
                scroll: ScrollHandle::default(),
                scroll_to_checked: SCROLL_TO_CHECKED_FRAMES,
            };
            build(menu, window, cx)
        })
    }

    pub fn min_w(mut self, width: Pixels) -> Self {
        self.min_width = Some(width);
        self
    }

    pub fn item(mut self, item: PopupMenuItem) -> Self {
        self.rows.push(Row::Item(item));
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.rows.push(Row::Label(label.into()));
        self
    }

    /// A line between groups; never the first row and never two in a row.
    pub fn separator(mut self) -> Self {
        if !matches!(self.rows.last(), None | Some(Row::Separator)) {
            self.rows.push(Row::Separator);
        }
        self
    }

    pub fn submenu_with_icon(
        mut self,
        icon: Option<Icon>,
        label: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
        build: impl FnOnce(Self, &mut Window, &mut Context<Self>) -> Self,
    ) -> Self {
        let label = label.into();
        let menu = Self::build(window, cx, build);
        let parent = cx.weak_entity();
        let level = self.level + 1;
        menu.update(cx, |menu, _| {
            menu.parent = Some(parent);
            menu.level = level;
            menu.label = Some(label.clone());
        });
        self.rows.push(Row::Submenu { icon, label, menu });
        self
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// What gets the focus back once the menu closes.
    pub(super) fn set_previous_focus(&mut self, focus: Option<FocusHandle>, cx: &mut App) {
        for row in &self.rows {
            if let Row::Submenu { menu, .. } = row {
                menu.update(cx, |menu, cx| menu.set_previous_focus(focus.clone(), cx));
            }
        }
        self.previous_focus = focus;
    }

    pub(super) fn previous_focus(&self) -> Option<FocusHandle> {
        self.previous_focus.clone()
    }

    /// Menus at the pointer start at their first row.
    pub(super) fn start_at_top(&mut self) {
        self.scroll_to_checked = 0;
    }

    fn open_submenu(&self) -> Option<&Entity<Self>> {
        match self.rows.get(self.selected?)? {
            Row::Submenu { menu, .. } => Some(menu),
            _ => None,
        }
    }

    fn enabled(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.rows.iter().enumerate().filter_map(|(ix, row)| row.is_enabled().then_some(ix))
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.selected != Some(ix) {
            self.selected = Some(ix);
            self.scroll.scroll_to_item(ix);
            cx.notify();
        }
    }

    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let from = self.selected.unwrap_or(0);
        let target = self.enabled().rev().find(|ix| *ix < from);
        if let Some(ix) = target.or_else(|| self.enabled().next_back()) {
            self.select(ix, cx);
        }
    }

    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let from = self.selected;
        let target = self.enabled().find(|ix| from.is_none_or(|from| *ix > from));
        if let Some(ix) = target.or_else(|| self.enabled().next()) {
            self.select(ix, cx);
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.move_sideways(true, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.move_sideways(false, window, cx);
    }

    /// Toward a submenu enters it, away from it goes back to the parent.
    fn move_sideways(&mut self, left: bool, window: &mut Window, cx: &mut Context<Self>) {
        let submenu = self.open_submenu().cloned();
        let submenu_is_left = submenu.as_ref().is_some_and(|menu| menu.read(cx).left_of_parent);
        if let Some(menu) = submenu {
            if submenu_is_left == left {
                self.enter_submenu(&menu, window, cx);
            } else {
                menu.update(cx, |menu, cx| {
                    menu.selected = None;
                    cx.notify();
                });
            }
            return;
        }
        match self.parent.as_ref().map(WeakEntity::upgrade) {
            Some(Some(parent)) if left != self.left_of_parent => {
                self.selected = None;
                parent.update(cx, |parent, cx| {
                    parent.focus.focus(window, cx);
                    cx.notify();
                });
            }
            Some(_) => {}
            None => cx.propagate(),
        }
    }

    fn enter_submenu(&self, menu: &Entity<Self>, window: &mut Window, cx: &mut Context<Self>) {
        menu.update(cx, |menu, cx| {
            let first = menu.enabled().next();
            menu.selected = first;
            menu.focus.focus(window, cx);
            cx.notify();
        });
        cx.notify();
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(&ClickEvent::default(), window, cx);
    }

    fn activate(&mut self, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        match self.selected.and_then(|ix| self.rows.get(ix)) {
            Some(Row::Item(item)) if !item.disabled => {
                if let Some(on_click) = item.on_click.clone() {
                    on_click(event, window, cx);
                }
                self.dismiss(&Cancel, window, cx);
            }
            Some(Row::Submenu { menu, .. }) => {
                let menu = menu.clone();
                self.enter_submenu(&menu, window, cx);
            }
            _ => {}
        }
    }

    fn dismiss(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = None;
        cx.emit(DismissEvent);
        // A choice may have moved the focus on purpose.
        let focus_moved =
            window.focused(cx).is_some() && !self.focus.contains_focused(window, cx);
        if !focus_moved && let Some(focus) = &self.previous_focus {
            window.focus(focus, cx);
        }
        if let Some(parent) = self.parent.clone() {
            parent.update(cx, |parent, cx| parent.dismiss(&Cancel, window, cx)).ok();
        }
    }

    fn pressed_outside(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_parent = self
            .parent
            .as_ref()
            .and_then(WeakEntity::upgrade)
            .is_some_and(|parent| parent.read(cx).bounds.contains(&event.position));
        // An open submenu decides itself.
        if !on_parent && self.open_submenu().is_none() {
            self.dismiss(&Cancel, window, cx);
        }
    }

    fn hovered(&mut self, ix: usize, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        let row = &self.rows[ix];
        if over {
            let target = row.is_enabled().then_some(ix);
            let leaves_submenu = self.selected != target
                && self
                    .open_submenu()
                    .is_some_and(|menu| menu.read(cx).focus.contains_focused(window, cx));
            if leaves_submenu {
                self.focus.focus(window, cx);
            }
            self.selected = target;
        } else if !matches!(row, Row::Submenu { .. })
            && self.selected == Some(ix)
            && !window.last_input_was_keyboard()
        {
            self.selected = None;
        }
        cx.notify();
    }

    /// A long menu opens with its checked item in view.
    fn show_checked(&mut self, cx: &mut Context<Self>) {
        if self.rows.len() <= MAX_ROWS || self.scroll_to_checked == 0 {
            return;
        }
        let Some(ix) = self.rows.iter().position(Row::is_checked).filter(|ix| *ix > 0) else {
            self.scroll_to_checked = 0;
            return;
        };
        if let (Some(first), Some(checked)) =
            (self.scroll.bounds_for_item(0), self.scroll.bounds_for_item(ix))
        {
            self.scroll_to_checked = 0;
            let mut offset = self.scroll.offset();
            offset.y = first.top() - checked.top();
            self.scroll.set_offset(offset);
        } else {
            self.scroll_to_checked -= 1;
            cx.notify();
        }
    }

    fn render_row(
        &self,
        ix: usize,
        icons: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = &self.rows[ix];
        let theme = cx.theme();
        let selected = self.selected == Some(ix);
        let enabled = row.is_enabled();
        // The corners run parallel to those of the menu.
        let radius = (theme.radius - space::X1.to_pixels(window.rem_size())).max(px(0.));
        let highlight = theme.accent;
        let icon = |icon: Option<&Icon>, checked: bool| {
            icons.then(|| {
                let icon = match icon {
                    Some(icon) => icon.clone(),
                    None if checked => Icon::new(IconName::Check),
                    None => {
                        return div().flex_none().size(rems(0.75)).into_any_element();
                    }
                };
                if icon.has_size() { icon } else { icon.xsmall() }.into_any_element()
            })
        };
        let line = |label: &SharedString| {
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label.clone())
        };
        let view = h_flex()
            .id(ix)
            .relative()
            .gap_x(space::X1)
            .px(space::X2)
            .text_size(text::SM)
            .rounded(radius)
            .text_color(if enabled { theme.foreground } else { theme.muted_foreground })
            .aria_selected(selected)
            .on_hover(cx.listener(move |this, over, window, cx| {
                this.hovered(ix, *over, window, cx);
            }))
            .when(row.is_choice(), |view| view.role(Role::MenuItem))
            .when(enabled, |view| {
                view.hover(move |style| style.bg(highlight))
                    .when(selected, |view| view.bg(highlight))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, event, window, cx| {
                        cx.stop_propagation();
                        window.prevent_default();
                        this.selected = Some(ix);
                        this.activate(event, window, cx);
                    }))
            });
        match row {
            Row::Separator => view
                .h(px(2.))
                .flex_shrink_0()
                .p_0()
                .my(space::HALF)
                .mx(-space::X1)
                .rounded_none()
                .border_b_1()
                .border_color(theme.border),
            Row::Label(label) => {
                view.cursor_default().aria_label(label.clone()).children(icon(None, false)).child(
                    div().flex_1().child(label.clone()),
                )
            }
            Row::Item(item) => {
                let view = view
                    .children(icon(item.icon.as_ref(), item.checked))
                    .when(item.checked, |view| view.aria_toggled(Toggled::True));
                match &item.content {
                    Content::Text(label) => {
                        view.h(control::MENU_ROW).aria_label(label.clone()).child(line(label))
                    }
                    Content::Drawn(build) => {
                        view.min_h(control::MENU_ROW).child(build(window, cx))
                    }
                }
            }
            Row::Submenu { icon: own, label, menu } => view
                .min_h(control::MENU_ROW)
                .aria_label(label.clone())
                .aria_expanded(selected)
                .children(icon(own.as_ref(), false))
                .child(line(label))
                .child(
                    Icon::new(IconName::ChevronRight)
                        .xsmall()
                        .flex_shrink_0()
                        .text_color(theme.muted_foreground),
                )
                .when(selected, |view| view.child(self.render_submenu(menu.clone()))),
        }
    }

    /// Places the submenu beside its row, on the other side if there is no room.
    fn render_submenu(&self, menu: Entity<Self>) -> impl IntoElement + use<> {
        let priority = layer_priority(POPUP_PRIORITY + self.level + 1);
        canvas(
            move |row, window, cx| {
                let rem = window.rem_size();
                let (across, up) = (space::X2.to_pixels(rem), space::X1.to_pixels(rem));
                let target =
                    row.extend(Edges { top: up, right: across, bottom: up, left: across });
                let mut submenu = deferred(
                    anchored()
                        .attach(target, Anchor::TopRight)
                        .anchor(Anchor::TopLeft)
                        .snap_to_window_with_margin(EDGE)
                        .child(div().id("submenu").test_support().occlude().child(menu)),
                )
                .with_priority(priority)
                .into_any_element();
                submenu.prepaint_as_root(row.origin, AvailableSpace::min_size(), window, cx);
                submenu
            },
            |_, mut submenu, window, cx| submenu.paint(window, cx),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

impl EventEmitter<DismissEvent> for PopupMenu {}

impl Focusable for PopupMenu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PopupMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.show_checked(cx);
        let entity = cx.entity();
        let scrolls = self.rows.len() > MAX_ROWS;
        let max_height = (window.window_bounds().get_bounds().size.height * 0.5)
            .min(rems(28.125).to_pixels(window.rem_size()));
        let icons = self.rows.iter().any(Row::has_icon);
        let choices = self.rows.iter().filter(|row| row.is_choice()).count();
        let mut position = 0;
        let last = self.rows.len().saturating_sub(1);
        let rows: Vec<_> = (0..self.rows.len())
            .filter(|ix| *ix != last || !matches!(self.rows[*ix], Row::Separator))
            .map(|ix| {
                let view = self.render_row(ix, icons, window, cx);
                let view = if self.rows[ix].is_choice() {
                    position += 1;
                    view.aria_position_in_set(position).aria_size_of_set(choices)
                } else {
                    view
                };
                view.test_support().a11y_disabled(!self.rows[ix].is_enabled())
            })
            .collect();
        v_flex()
            .id("popup-menu")
            .test_support()
            .role(Role::Menu)
            .when_some(self.label.clone(), |view, label| view.aria_label(label))
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::dismiss))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .popover_style(cx)
            .relative()
            .occlude()
            .child(
                v_flex()
                    .id("items")
                    .p(space::X1)
                    .gap_y(space::HALF)
                    .min_w(rems(8.))
                    .max_w(rems(31.25))
                    .when_some(self.min_width, |view, width| view.min_w(width))
                    .when(scrolls, |view| {
                        view.max_h(max_height).overflow_y_scroll().track_scroll(&self.scroll)
                    })
                    .children(rows),
            )
            .on_prepaint(move |bounds, _, cx| {
                entity.update(cx, |menu, cx| {
                    menu.bounds = bounds;
                    if let Some(parent) = menu.parent.as_ref().and_then(WeakEntity::upgrade) {
                        menu.left_of_parent =
                            bounds.center().x < parent.read(cx).bounds.center().x;
                    }
                });
            })
            .when(scrolls, |view| view.child(scrollbar("scrollbar", &self.scroll)))
    }
}

type Build = Rc<dyn Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu>;

/// Turns a button into one that opens a menu.
pub trait DropdownMenu: Sized {
    fn dropdown_menu(
        self,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> DropdownButton {
        self.dropdown_menu_with_anchor(Anchor::TopLeft, build)
    }

    fn dropdown_menu_with_anchor(
        self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> DropdownButton;
}

impl DropdownMenu for Button {
    fn dropdown_menu_with_anchor(
        mut self,
        anchor: Anchor,
        build: impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static,
    ) -> DropdownButton {
        let id = self.interactivity().element_id.clone().unwrap_or(0usize.into());
        DropdownButton { id, anchor, trigger: self, build: Rc::new(build) }
    }
}

#[derive(IntoElement)]
pub struct DropdownButton {
    id: ElementId,
    anchor: Anchor,
    trigger: Button,
    build: Build,
}

impl RenderOnce for DropdownButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = SharedString::from(format!("dropdown-menu:{:?}", self.id));
        let open_menu =
            window.use_keyed_state(id.clone(), cx, |_, _| None::<Entity<PopupMenu>>);
        let build = self.build;
        Popover::new(SharedString::from(format!("popover:{id}")))
            .appearance(false)
            .overlay_closable(false)
            .trigger(self.trigger)
            .anchor(self.anchor)
            .content(move |_, window, cx| {
                if let Some(menu) = open_menu.read(cx) {
                    return menu.clone();
                }
                let menu = PopupMenu::build(window, cx, |menu, window, cx| {
                    build(menu, window, cx)
                });
                open_menu.update(cx, |open, _| *open = Some(menu.clone()));
                menu.focus_handle(cx).focus(window, cx);
                let popover = cx.weak_entity();
                let open_menu = open_menu.downgrade();
                window
                    .subscribe(&menu, cx, move |_, _: &DismissEvent, window, cx| {
                        popover.update(cx, |popover, cx| popover.dismiss(window, cx)).ok();
                        open_menu.update(cx, |open, _| *open = None).ok();
                    })
                    .detach();
                menu
            })
    }
}
