//! Pages of settings with a searchable list of them at the side.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Button, Empty, Icon, IconName, Input, InputEvent, InputState,
    ScrollableElement as _,
    scroll::scrollbar,
    tokens::{space, text},
};
use crate::language::tr;
use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, InteractiveElement as _,
    IntoElement, ListAlignment, ListState, ParentElement as _, Pixels, RenderOnce, SharedString,
    Styled as _, Subscription, Window, div, list, prelude::FluentBuilder as _, px, relative,
};
use gpui_base::{ScrollBounce, input::Escape, v_flex};
use std::rc::Rc;

/// Wider rows would put the control too far from its name.
pub const CONTENT: Pixels = px(760.);

type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type PageShown = Rc<dyn Fn(usize, &mut App)>;
type SideEntry = Box<dyn Fn(usize, bool, &App) -> Button>;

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
                (ix, (item.build)(window, cx))
            })
            .collect();
        let theme = cx.theme();
        let rows = items.into_iter().map(|(ix, item)| {
            div().id(SharedString::from(format!("item-{ix}"))).w_full().child(item)
        });
        v_flex()
            .id(SharedString::from(format!("group-{ix}")))
            .w_full()
            .pt(space::X6)
            .gap(space::X2)
            .child(
                v_flex()
                    .gap(space::X1)
                    .text_color(theme.muted_foreground)
                    .line_height(relative(text::CONTROL_LINE))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(self.title.clone()),
                    )
                    .children(
                        self.description
                            .clone()
                            .map(|text| div().text_size(text::SM).line_height(text::LINE).child(text)),
                    ),
            )
            // One card for what belongs together; space alone parts its rows.
            .child(
                v_flex()
                    .w_full()
                    .p(space::X4)
                    .gap(space::X4)
                    .rounded(theme.radius_lg)
                    .border_1()
                    .border_color(theme.border)
                    // Light enough that buttons still stand out from it.
                    .bg(theme.group_box.opacity(0.4))
                    .children(rows),
            )
            .into_any_element()
    }
}

pub struct SettingPage {
    title: SharedString,
    groups: Vec<SettingGroup>,
}

impl SettingPage {
    pub fn new(title: impl Into<SharedString>, groups: Vec<SettingGroup>) -> Self {
        Self { title: title.into(), groups }
    }
}

#[derive(IntoElement)]
pub struct Settings {
    id: ElementId,
    pages: Vec<SettingPage>,
    /// Draws the entry of a page at the side, given whether the page is open.
    entry: SideEntry,
    sidebar_width: Pixels,
    padding: Pixels,
    first_page: usize,
    on_page: Option<PageShown>,
    header: Option<AnyElement>,
}

impl Settings {
    pub fn new(
        id: impl Into<ElementId>,
        pages: Vec<SettingPage>,
        entry: impl Fn(usize, bool, &App) -> Button + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            pages,
            entry: Box::new(entry),
            sidebar_width: px(200.),
            padding: px(16.),
            first_page: 0,
            on_page: None,
            header: None,
        }
    }

    pub fn sidebar_width(mut self, width: Pixels) -> Self {
        self.sidebar_width = width;
        self
    }

    /// Space around the page.
    pub fn padding(mut self, padding: Pixels) -> Self {
        self.padding = padding;
        self
    }

    /// Shown above the search.
    pub fn header(mut self, header: impl IntoElement) -> Self {
        self.header = Some(header.into_any_element());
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

struct State {
    page: usize,
    /// The page of the last frame.
    drawn: Option<usize>,
    search: Entity<InputState>,
    _search_changed: Subscription,
}

impl State {
    fn new(page: usize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx));
        Self {
            page,
            drawn: None,
            _search_changed: cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            search,
        }
    }
}

impl RenderOnce for Settings {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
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
        let mut open = state.read(cx).page;
        if shown.get(open).is_none_or(Vec::is_empty)
            && let Some(page) = shown.iter().position(|groups| !groups.is_empty())
        {
            open = page;
        }
        let changed = state.update(cx, |state, _| {
            state.page = open;
            state.drawn.replace(open).is_some_and(|page| page != open)
        });
        if changed && let Some(shown) = self.on_page.clone() {
            cx.defer(move |cx| shown(open, cx));
        }
        let content = match shown.get(open) {
            Some(groups) if !groups.is_empty() => self.pages[open]
                .render(open, groups, self.padding, query, window, cx)
                .into_any_element(),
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
        div()
            .id(self.id.clone())
            .size_full()
            .flex()
            .child(self.render_sidebar(&state, &search, &shown, open, cx))
            .child(div().flex_1().min_w_0().h_full().child(content))
    }
}

impl Settings {
    fn render_sidebar(
        &mut self,
        state: &Entity<State>,
        search: &Entity<InputState>,
        shown: &[Vec<usize>],
        open: usize,
        cx: &mut App,
    ) -> AnyElement {
        let entries: Vec<_> = (0..self.pages.len())
            .filter(|ix| !shown[*ix].is_empty())
            .map(|ix| {
                let state = state.clone();
                (self.entry)(ix, ix == open, cx).on_click(move |_, _, cx| {
                    state.update(cx, |state, cx| {
                        state.page = ix;
                        cx.notify();
                    });
                })
            })
            .collect();
        let theme = cx.theme();
        let clean = search.clone();
        v_flex()
            .id("settings-sidebar")
            .flex_none()
            .w(self.sidebar_width)
            .h_full()
            .min_h_0()
            .p(space::X2)
            .gap(space::X2)
            .bg(theme.sidebar)
            .text_color(theme.foreground)
            // A theme with one color for both needs a line between them.
            .when(theme.sidebar == theme.group_box, |side| {
                side.border_r_1().border_color(theme.border)
            })
            .children(self.header.take())
            .child(
                div()
                    .id("header")
                    .flex_none()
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
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(v_flex().gap(px(2.)).children(entries)),
            )
            .into_any_element()
    }
}

struct PageState {
    list: ListState,
    query: String,
    groups: Vec<usize>,
}

impl SettingPage {
    fn render(
        &self,
        ix: usize,
        shown: &[usize],
        padding: Pixels,
        query: String,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let page_id = SharedString::from(format!("list-state:{ix}"));
        let page = window.use_keyed_state(page_id, cx, |_, _| PageState {
            list: ListState::new(shown.len(), ListAlignment::Top, px(100.)),
            query: query.clone(),
            groups: shown.to_vec(),
        });
        page.update(cx, |page, _| {
            if page.query != query || page.groups != shown {
                page.list.reset(shown.len());
                page.query.clone_from(&query);
                page.groups = shown.to_vec();
            }
        });
        let scroll = page.read(cx).list.clone();
        let groups: Vec<_> = shown.iter().map(|ix| (*ix, self.groups[*ix].clone())).collect();
        let last = groups.len() - 1;
        v_flex()
            .id(ix)
            .size_full()
            .child(
                div()
                    .flex_none()
                    .px(padding)
                    .pt(padding)
                    .text_xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(ScrollBounce::new(
                        "bounce",
                        &scroll,
                        list(scroll.clone(), move |ix, window, cx| {
                            let (group_ix, group) = &groups[ix];
                            div()
                                .w_full()
                                .px(padding)
                                .when(ix == last, |view| view.pb(padding))
                                .child(
                                    div()
                                        .w_full()
                                        .max_w(CONTENT)
                                        .child(group.render(*group_ix, &query, window, cx)),
                                )
                                .into_any_element()
                        })
                        .size_full(),
                    ))
                    .child(scrollbar("scrollbar", &scroll)),
            )
    }
}
