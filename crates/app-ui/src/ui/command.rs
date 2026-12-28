//! A search field over a short list of choices.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Icon, IconName, Input, InputEvent, InputState,
    scroll::scrollbar,
    tokens::{space, text},
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Pixels, Render, RenderOnce, Role, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_base::{
    A11yDisabledExt as _, IndexPath, ScrollBounce, StyledExt as _, TestSupportExt as _,
    actions::{Cancel, Confirm, SelectDown, SelectUp},
    h_flex, v_flex,
};
use std::rc::Rc;

const CONTEXT: &str = "Command";

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm { secondary: false }, Some(CONTEXT)),
        KeyBinding::new("up", SelectUp, Some(CONTEXT)),
        KeyBinding::new("down", SelectDown, Some(CONTEXT)),
    ]);
}

type Draw = Box<dyn Fn(&mut Window, &mut App) -> AnyElement>;

pub struct CommandItem {
    label: SharedString,
    /// Lowercase texts the search looks into.
    haystack: Vec<String>,
    disabled: bool,
    build: Draw,
}

impl CommandItem {
    /// `label` names the choice for the search and for screen readers.
    pub fn new<E: IntoElement>(
        label: impl Into<SharedString>,
        build: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        let label = label.into();
        Self {
            haystack: vec![label.to_lowercase()],
            label,
            disabled: false,
            build: Box::new(move |window, cx| build(window, cx).into_any_element()),
        }
    }

    /// Further words that find this choice.
    pub fn keywords(mut self, keywords: impl IntoIterator<Item = SharedString>) -> Self {
        self.haystack.extend(keywords.into_iter().map(|word| word.to_lowercase()));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

pub struct CommandGroup {
    label: SharedString,
    items: Vec<CommandItem>,
}

impl CommandGroup {
    pub fn new(label: impl Into<SharedString>, items: Vec<CommandItem>) -> Self {
        Self { label: label.into(), items }
    }
}

type OnConfirm = Rc<dyn Fn(IndexPath, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Command {
    state: Entity<CommandState>,
    model: Model,
}

struct Model {
    placeholder: SharedString,
    /// What the list says when nothing fits.
    empty: SharedString,
    max_height: Pixels,
    groups: Vec<CommandGroup>,
    on_confirm: Option<OnConfirm>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            placeholder: SharedString::default(),
            empty: SharedString::default(),
            max_height: px(300.),
            groups: Vec::new(),
            on_confirm: None,
        }
    }
}

impl Command {
    pub fn new(state: &Entity<CommandState>) -> Self {
        Self { state: state.clone(), model: Model::default() }
    }

    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.model.placeholder = text.into();
        self
    }

    pub fn empty(mut self, text: impl Into<SharedString>) -> Self {
        self.model.empty = text.into();
        self
    }

    pub fn max_h(mut self, height: Pixels) -> Self {
        self.model.max_height = height;
        self
    }

    pub fn group(mut self, group: CommandGroup) -> Self {
        self.model.groups.push(group);
        self
    }

    /// Receives the group as `section` and the choice in it as `row`.
    pub fn on_confirm(
        mut self,
        callback: impl Fn(IndexPath, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.model.on_confirm = Some(Rc::new(callback));
        self
    }
}

impl RenderOnce for Command {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.state.update(cx, |state, cx| state.install(self.model, window, cx));
        self.state
    }
}

/// A choice that fits the search.
struct Match {
    index: IndexPath,
    /// Its place among everything the list draws, headings included.
    row: usize,
    disabled: bool,
}

pub struct CommandState {
    query: Entity<InputState>,
    focus: FocusHandle,
    model: Model,
    matches: Vec<Match>,
    selected: Option<usize>,
    scroll: ScrollHandle,
    _query_changed: Subscription,
}

impl CommandState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        Self {
            _query_changed: cx.subscribe(&query, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.update_matches(cx);
                    this.selected = this.first_enabled();
                    this.scroll.scroll_to_item(0);
                    cx.notify();
                }
            }),
            query,
            focus: cx.focus_handle(),
            model: Model::default(),
            matches: Vec::new(),
            selected: None,
            scroll: ScrollHandle::default(),
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.query.update(cx, |query, cx| query.focus(window, cx));
    }

    /// Takes over fresh choices and keeps the selected one if it is still there.
    fn install(&mut self, model: Model, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selected.map(|ix| self.matches[ix].index);
        self.query.update(cx, |query, cx| {
            if *query.presentation().placeholder() != model.placeholder {
                query.set_placeholder(model.placeholder.clone(), window, cx);
            }
        });
        self.model = model;
        self.update_matches(cx);
        self.selected = self
            .matches
            .iter()
            .position(|found| !found.disabled && Some(found.index) == selected)
            .or_else(|| self.first_enabled());
    }

    fn first_enabled(&self) -> Option<usize> {
        self.matches.iter().position(|found| !found.disabled)
    }

    fn update_matches(&mut self, cx: &App) {
        let query = self.query.read(cx).value().trim().to_lowercase();
        self.matches.clear();
        let mut row = 0;
        for (section, group) in self.model.groups.iter().enumerate() {
            let found = group
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| item.haystack.iter().any(|text| text.contains(&query)));
            // The heading of the group is drawn before its first match.
            for (nth, (ix, item)) in found.enumerate() {
                row += if nth == 0 { 2 } else { 1 };
                self.matches.push(Match {
                    index: IndexPath::new(ix).section(section),
                    row: row - 1,
                    disabled: item.disabled,
                });
            }
        }
    }

    fn select_by(&mut self, step: isize, cx: &mut Context<Self>) {
        let len = self.matches.len();
        let Some(mut ix) = self.selected else { return };
        for _ in 0..len {
            ix = ix.wrapping_add_signed(step + len as isize) % len;
            if !self.matches[ix].disabled {
                self.scroll.scroll_to_item(self.matches[ix].row);
                self.selected = Some(ix);
                cx.notify();
                return;
            }
        }
    }

    fn confirm(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.matches.get(ix).filter(|found| !found.disabled) else {
            return;
        };
        if let Some(on_confirm) = self.model.on_confirm.clone() {
            let index = found.index;
            window.defer(cx, move |window, cx| on_confirm(index, window, cx));
        }
    }

    /// Escape empties the search first and closes only then.
    fn cancel(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        if self.query.read(cx).value().is_empty() {
            cx.propagate();
        } else {
            self.query.update(cx, |query, cx| query.set_value("", window, cx));
            self.update_matches(cx);
            self.selected = self.first_enabled();
            cx.notify();
        }
    }

    fn render_match(&self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Match { index, disabled, .. } = self.matches[ix];
        let item = &self.model.groups[index.section].items[index.row];
        let selected = self.selected == Some(ix);
        let theme = cx.theme();
        let accent = theme.accent;
        h_flex()
            .id(index)
            .test_support()
            .role(Role::ListBoxOption)
            .aria_label(item.label.clone())
            .aria_selected(selected)
            .flex_none()
            .gap(space::X2)
            .px(space::X2)
            .py(space::X1_5)
            .text_size(text::SM)
            .rounded(theme.radius)
            .when(selected, |view| view.bg(accent))
            .when(disabled, |view| view.text_color(theme.muted_foreground))
            .when(!disabled, |view| {
                view.cursor_default()
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over && this.selected != Some(ix) {
                            this.selected = Some(ix);
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.confirm(ix, window, cx);
                    }))
            })
            .child((item.build)(window, cx))
            .a11y_disabled(disabled)
            .into_any_element()
    }
}

impl Render for CommandState {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows = Vec::with_capacity(self.matches.len() + self.model.groups.len());
        let mut section = None;
        for ix in 0..self.matches.len() {
            let index = self.matches[ix].index;
            if section.replace(index.section) != Some(index.section) {
                rows.push(
                    div()
                        .flex_none()
                        .px(space::X2)
                        .py(space::X1_5)
                        .text_size(text::XS)
                        .font_medium()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.model.groups[index.section].label.clone())
                        .into_any_element(),
                );
            }
            rows.push(self.render_match(ix, window, cx));
        }
        let theme = cx.theme();
        let empty = rows.is_empty();
        v_flex()
            .id("command")
            .test_support()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.select_by(-1, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.select_by(1, cx)))
            .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                if let Some(ix) = this.selected {
                    this.confirm(ix, window, cx);
                }
            }))
            .on_action(cx.listener(Self::cancel))
            .w_full()
            .overflow_hidden()
            .bg(theme.popover)
            .text_color(theme.foreground)
            .child(
                div()
                    .flex_none()
                    .px(space::X3)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Input::new(&self.query)
                            .prefix(
                                Icon::new(IconName::Search).text_color(theme.muted_foreground),
                            )
                            .frame(false)
                            .p_0(),
                    ),
            )
            .child(
                v_flex()
                    .id("command-list-container")
                    .role(Role::ListBox)
                    .relative()
                    .max_h(self.model.max_height)
                    .overflow_hidden()
                    .when(empty, |view| {
                        view.child(
                            div()
                                .p(space::X6)
                                .w_full()
                                .text_center()
                                .text_size(text::SM)
                                .text_color(theme.muted_foreground)
                                .child(self.model.empty.clone()),
                        )
                    })
                    .when(!empty, |view| {
                        view.child(ScrollBounce::new(
                            "bounce",
                            &self.scroll,
                            v_flex()
                                .id("command-list")
                                .p(space::X1)
                                .max_h(self.model.max_height)
                                .overflow_y_scroll()
                                .track_scroll(&self.scroll)
                                .children(rows),
                        ))
                        .child(scrollbar("scrollbar", &self.scroll))
                    }),
            )
    }
}
