//! Pages of settings with a searchable list of them at the side.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Empty, Icon, IconName, Input, InputEvent, InputState,
    scroll::scrollbar,
    tokens::{motion, space, text},
    tree::{Tree, TreeItem},
};
use crate::language::tr;
use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _,
    IntoElement, ListAlignment, ListOffset, ListState, ParentElement as _, Pixels, RenderOnce,
    SharedString, Styled as _, Subscription, Window, deferred, div, list,
    prelude::FluentBuilder as _, px, relative,
};
use gpui_base::{
    ResizeHandleContext, ResizeHandleState, ScrollBounce, Transition, h_resizable,
    input::Escape, resizable_panel, transition, v_flex,
};
use std::{rc::Rc, time::Duration};

const SIDEBAR: std::ops::Range<Pixels> = px(160.)..px(360.);

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type PageShown = Rc<dyn Fn(usize, &mut App)>;

/// One row that draws itself and is found by its keywords.
#[derive(Clone)]
pub struct SettingItem {
    keywords: Rc<[String]>,
    build: Draw,
}

impl SettingItem {
    pub fn new<E: IntoElement>(
        keywords: impl IntoIterator<Item = SharedString>,
        build: impl Fn(&mut Window, &mut App) -> E + 'static,
    ) -> Self {
        Self {
            keywords: keywords.into_iter().map(|word| word.to_lowercase()).collect(),
            build: Rc::new(move |window, cx| build(window, cx).into_any_element()),
        }
    }

    fn matches(&self, query: &str) -> bool {
        query.is_empty() || self.keywords.iter().any(|word| word.contains(query))
    }
}

#[derive(Clone)]
pub struct SettingGroup {
    title: SharedString,
    description: Option<SharedString>,
    items: Vec<SettingItem>,
}

impl SettingGroup {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), description: None, items: Vec::new() }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn item(mut self, item: SettingItem) -> Self {
        self.items.push(item);
        self
    }

    fn titled(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query)
    }

    fn matches(&self, query: &str) -> bool {
        self.titled(query) || self.items.iter().any(|item| item.matches(query))
    }

    fn render(&self, ix: usize, query: &str, window: &mut Window, cx: &mut App) -> AnyElement {
        // Found by its own title or that of its page, a group shows all of its rows.
        let whole = self.titled(query) || !self.items.iter().any(|item| item.matches(query));
        let items: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| whole || item.matches(query))
            .map(|(ix, item)| {
                div()
                    .id(SharedString::from(format!("item-{ix}")))
                    .w_full()
                    .child((item.build)(window, cx))
            })
            .collect();
        let theme = cx.theme();
        v_flex()
            .id(SharedString::from(format!("group-{ix}")))
            .w_full()
            .py(space::X4)
            .gap(space::X4)
            .child(
                v_flex()
                    .gap(space::X1)
                    .text_color(theme.muted_foreground)
                    .line_height(relative(text::CONTROL_LINE))
                    .child(self.title.clone())
                    .children(
                        self.description
                            .clone()
                            .map(|text| div().text_size(text::SM).line_height(text::LINE).child(text)),
                    ),
            )
            .child(
                v_flex()
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .p(space::X4)
                    .gap(space::X4)
                    .children(items),
            )
            .into_any_element()
    }
}

pub struct SettingPage {
    title: SharedString,
    icon: Icon,
    groups: Vec<SettingGroup>,
}

impl SettingPage {
    pub fn new(
        title: impl Into<SharedString>,
        icon: impl Into<Icon>,
        groups: Vec<SettingGroup>,
    ) -> Self {
        Self { title: title.into(), icon: icon.into(), groups }
    }
}

#[derive(IntoElement)]
pub struct Settings {
    id: ElementId,
    pages: Vec<SettingPage>,
    sidebar_width: Pixels,
    first_page: usize,
    on_page: Option<PageShown>,
}

impl Settings {
    pub fn new(id: impl Into<ElementId>, pages: Vec<SettingPage>) -> Self {
        Self { id: id.into(), pages, sidebar_width: px(250.), first_page: 0, on_page: None }
    }

    pub fn sidebar_width(mut self, width: Pixels) -> Self {
        self.sidebar_width = width;
        self
    }

    /// The page to begin with.
    pub fn first_page(mut self, page: usize) -> Self {
        self.first_page = page;
        self
    }

    /// Runs after another page came into view, also when a search brought it there.
    pub fn on_page(mut self, shown: impl Fn(usize, &mut App) + 'static) -> Self {
        self.on_page = Some(Rc::new(shown));
        self
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Selection {
    page: usize,
    group: Option<usize>,
}

struct State {
    selected: Selection,
    /// A chosen group that the page still has to scroll to.
    scroll_to: Option<usize>,
    /// The page the side list was unfolded for.
    unfolded: Option<usize>,
    search: Entity<InputState>,
    _search_changed: Subscription,
}

impl State {
    fn new(page: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        Self {
            selected: Selection { page, group: None },
            scroll_to: None,
            unfolded: None,
            _search_changed: cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            search,
        }
    }

    fn select(&mut self, selected: Selection, cx: &mut Context<Self>) {
        self.selected = selected;
        self.scroll_to = selected.group;
        cx.notify();
    }
}

impl RenderOnce for Settings {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let first_page = self.first_page;
        let state = window
            .use_keyed_state(self.id.clone(), cx, |window, cx| State::new(first_page, window, cx));
        let search = state.read(cx).search.clone();
        let placeholder = tr("Search…");
        if *search.read(cx).presentation().placeholder() != placeholder {
            search.update(cx, |search, cx| search.set_placeholder(placeholder, window, cx));
        }
        let query = search.read(cx).value().to_lowercase();
        // The groups of each page that fit the search.
        let shown: Vec<Vec<usize>> = self
            .pages
            .iter()
            .map(|page| {
                let titled = page.title.to_lowercase().contains(&query);
                (0..page.groups.len())
                    .filter(|ix| titled || page.groups[*ix].matches(&query))
                    .collect()
            })
            .collect();
        // A page without a match gives way to the first one that has some.
        let before = state.read(cx).selected;
        let mut selected = before;
        if shown.get(selected.page).is_none_or(Vec::is_empty)
            && let Some(page) = shown.iter().position(|groups| !groups.is_empty())
        {
            selected = Selection { page, group: None };
        }
        selected.group = selected.group.filter(|ix| shown[selected.page].contains(ix));
        let reveal = state.update(cx, |state, _| {
            if selected != before {
                state.selected = selected;
                state.scroll_to = None;
            }
            state.unfolded.replace(selected.page).is_some_and(|page| page != selected.page)
        });
        if reveal && let Some(shown) = self.on_page.clone() {
            cx.defer(move |cx| shown(selected.page, cx));
        }
        let sidebar = self.render_sidebar(&state, &search, &shown, selected, reveal, window, cx);
        let content = match shown.get(selected.page) {
            Some(groups) if !groups.is_empty() => {
                self.pages[selected.page]
                    .render(selected, groups, &state, query, window, cx)
                    .into_any_element()
            }
            _ => div()
                .size_full()
                .debug_selector(|| "settings-no-results".into())
                .child(
                    Empty::new(
                        IconName::Search,
                        tr("No matching settings"),
                        tr("Try a different keyword."),
                    )
                    .size_full(),
                )
                .into_any_element(),
        };
        div().relative().size_full().child(
            h_resizable(self.id)
                .with_handle_appearance(Rc::new(|handle, window, cx| {
                    Some(resize_handle(handle, window, cx))
                }))
                .child(
                    resizable_panel().size(self.sidebar_width).size_range(SIDEBAR).child(sidebar),
                )
                .child(resizable_panel().child(content)),
        )
    }
}

impl Settings {
    fn render_sidebar(
        &self,
        state: &Entity<State>,
        search: &Entity<InputState>,
        shown: &[Vec<usize>],
        selected: Selection,
        reveal: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let on_click = |page, group| {
            let state = state.clone();
            Rc::new(move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                state.update(cx, |state, cx| state.select(Selection { page, group }, cx));
            })
        };
        let items: Vec<_> = self
            .pages
            .iter()
            .zip(shown)
            .enumerate()
            .filter(|(_, (_, groups))| !groups.is_empty())
            .map(|(ix, (page, groups))| {
                let is_shown = selected.page == ix;
                let several = groups.len() > 1;
                let children = groups.iter().filter(|_| several).map(|group| TreeItem {
                    label: page.groups[*group].title.clone(),
                    icon: None,
                    active: is_shown && selected.group == Some(*group),
                    reveal: false,
                    shown: false,
                    children: Vec::new(),
                    on_click: on_click(ix, Some(*group)),
                });
                TreeItem {
                    label: page.title.clone(),
                    icon: Some(page.icon.clone()),
                    active: is_shown && (selected.group.is_none() || !several),
                    reveal: is_shown && reveal,
                    shown: is_shown,
                    children: children.collect(),
                    on_click: on_click(ix, None),
                }
            })
            .collect();
        // The list scrolls a row into view that the arrow keys reach.
        let scroll = window
            .use_keyed_state("settings-sidebar-list", cx, |_, _| {
                ListState::new(1, ListAlignment::Top, px(100.))
            })
            .read(cx)
            .clone();
        let items = std::cell::Cell::new(Some(items));
        let theme = cx.theme();
        let clean = search.clone();
        v_flex()
            .id("settings-sidebar")
            .size_full()
            .overflow_hidden()
            .bg(theme.sidebar)
            .text_color(theme.foreground)
            .child(
                div()
                    .id("header")
                    .pt(space::X3)
                    .px(space::X3)
                    // Escape empties the search before it closes the settings.
                    .on_action(move |_: &Escape, window, cx| {
                        if clean.read(cx).value().is_empty() {
                            cx.propagate();
                        } else {
                            clean.update(cx, |search, cx| search.clean(window, cx));
                        }
                    })
                    .child(Input::new(search).prefix(Icon::new(IconName::Search)).cleanable()),
            )
            .child(
                div()
                    .id("content")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px(space::X3)
                    .child(ScrollBounce::new(
                        "bounce",
                        &scroll,
                        list(scroll.clone(), move |_, _, _| {
                            div()
                                .py(space::X3)
                                .children(
                                    items.take().map(|items| Tree::new("settings-tree", items)),
                                )
                                .into_any_element()
                        })
                        .size_full(),
                    ))
                    .child(scrollbar("scrollbar", &scroll)),
            )
            .into_any_element()
    }
}

struct PageState {
    list: ListState,
    query: String,
    groups: Vec<usize>,
    scroll_top: ListOffset,
    /// The page moved by itself, so the selection in the side list stays.
    moved_itself: bool,
}

impl SettingPage {
    fn render(
        &self,
        selected: Selection,
        shown: &[usize],
        state: &Entity<State>,
        query: String,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let page_id = SharedString::from(format!("list-state:{}", selected.page));
        let page = window.use_keyed_state(page_id, cx, |_, _| PageState {
            list: ListState::new(shown.len(), ListAlignment::Top, px(100.)),
            query: query.clone(),
            groups: shown.to_vec(),
            scroll_top: ListOffset::default(),
            moved_itself: false,
        });
        let changed = page.update(cx, |page, _| {
            let changed = page.query != query || page.groups != shown;
            if changed {
                page.list.reset(shown.len());
                page.query.clone_from(&query);
                page.groups = shown.to_vec();
            }
            changed
        });
        let scroll = page.read(cx).list.clone();
        let target = state
            .update(cx, |state, _| state.scroll_to.take())
            .or(selected.group.filter(|_| changed))
            .and_then(|group| shown.iter().position(|ix| *ix == group));
        if let Some(item_ix) = target {
            scroll.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) });
        }
        let top = scroll.logical_scroll_top();
        let moves_itself = changed || target.is_some();
        let scrolled = page.update(cx, |page, _| {
            let scrolled = !moves_itself && !page.moved_itself && page.scroll_top != top;
            page.scroll_top = top;
            page.moved_itself = moves_itself;
            scrolled
        });
        if scrolled {
            let at_end = scroll.is_scrolled_to_end() == Some(true);
            let group = Self::group_in_view(shown, selected.group, top.item_ix, at_end);
            if group != selected.group {
                state.update(cx, |state, _| state.selected.group = group);
                window.refresh();
            }
        }
        let groups: Vec<_> = shown.iter().map(|ix| (*ix, self.groups[*ix].clone())).collect();
        v_flex()
            .id(selected.page)
            .size_full()
            .child(
                div()
                    .p(space::X4)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .w_full()
                    .child(ScrollBounce::new(
                        "bounce",
                        &scroll,
                        list(scroll.clone(), move |ix, window, cx| {
                            let (group_ix, group) = &groups[ix];
                            div()
                                .w_full()
                                .px(space::X4)
                                .child(group.render(*group_ix, &query, window, cx))
                                .into_any_element()
                        })
                        .size_full(),
                    ))
                    .child(scrollbar("scrollbar", &scroll)),
            )
    }

    /// The group the side list marks after scrolling. At the end of the page several
    /// groups are in view; a chosen one of them stays marked.
    fn group_in_view(
        shown: &[usize],
        selected: Option<usize>,
        top: usize,
        at_end: bool,
    ) -> Option<usize> {
        if !at_end {
            return shown.get(top).copied();
        }
        let chosen = selected.and_then(|group| shown.iter().position(|ix| *ix == group));
        if chosen.is_some_and(|chosen| chosen > top) {
            selected
        } else {
            shown.last().copied()
        }
    }
}

/// The line between list and page. A grip grows on it under the pointer.
fn resize_handle(handle: &ResizeHandleContext, window: &mut Window, cx: &mut App) -> AnyElement {
    const GRIP: Pixels = px(3.);
    let (length, opacity) = match handle.state() {
        ResizeHandleState::Idle => (px(0.), 0.),
        ResizeHandleState::Hovered => (px(20.), 0.35),
        ResizeHandleState::Pressed => (px(28.), 0.6),
        ResizeHandleState::Dragging => (px(44.), 0.9),
    };
    let motion = Transition::new(Duration::from_millis(motion::FAST))
        .easing(cx.theme().motion.travel.clone());
    let length = transition("resize-grip-length", length, motion.clone(), window, cx);
    let opacity = transition("resize-grip-opacity", opacity, motion, window, cx).clamp(0., 1.);
    let theme = cx.theme();
    div()
        .flex_none()
        .flex()
        .items_center()
        .w(px(1.))
        .h_full()
        .bg(theme.border)
        .when(length > px(0.5), |line| {
            line.child(deferred(
                div()
                    .flex_none()
                    .rounded(theme.radius_full())
                    .bg(theme.muted_foreground)
                    .opacity(opacity)
                    .w(GRIP)
                    .h(length)
                    .ml((GRIP - px(1.)) * -0.5),
            ))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_list_follows_the_group_in_view() {
        let shown = [0, 2, 5];
        assert_eq!(SettingPage::group_in_view(&shown, None, 1, false), Some(2));
        assert_eq!(SettingPage::group_in_view(&shown, Some(5), 0, false), Some(0));
        // At the end a chosen group below the top one stays chosen.
        assert_eq!(SettingPage::group_in_view(&shown, Some(2), 0, true), Some(2));
        assert_eq!(SettingPage::group_in_view(&shown, Some(0), 1, true), Some(5));
    }
}
