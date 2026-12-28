//! Push buttons. `gpui-base` supplies focus, keys and the screen reader role.
//!
//! Sizes and state colors follow GPUI Component 1.1.0 (Apache-2.0, see
//! THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Icon, IconName, Sizable, Size, TooltipExt as _,
    style::{ThemeStyled as _, is_focus_visible},
    tokens::{alpha, control, space, text},
};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, Hsla, InteractiveElement, Interactivity,
    IntoElement, MouseButton, ParentElement, RenderOnce, SharedString,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Toggled, Window, div,
    prelude::FluentBuilder as _, relative, transparent_black,
};
use gpui_base::{Disableable, GlobalState, Selectable, StyledExt as _, h_flex};
use std::rc::Rc;

#[derive(Clone, Copy, Default, PartialEq)]
enum Look {
    #[default]
    Plain,
    /// Lets the surface show through.
    Outline,
    /// The one main action of a view.
    Primary,
    /// No surface until the pointer is over it.
    Ghost,
}

/// Fill, border and text of one state.
type Paint = (Hsla, Hsla, Hsla);

impl Look {
    fn normal(self, cx: &App) -> Paint {
        let theme = cx.theme();
        match self {
            Self::Plain => (theme.button, theme.input, theme.foreground),
            Self::Outline => (theme.input_background, theme.input, theme.foreground),
            Self::Primary => (theme.primary, theme.primary, theme.primary_foreground),
            Self::Ghost => (transparent_black(), transparent_black(), theme.foreground),
        }
    }

    fn fill(self, bg: Hsla, cx: &App) -> Paint {
        let (_, border, text) = self.normal(cx);
        (bg, border, text)
    }

    fn hovered(self, cx: &App) -> Paint {
        let theme = cx.theme();
        self.fill(
            match self {
                Self::Plain => theme.button_hover,
                Self::Outline => theme.input.opacity(alpha::FIELD_HOVER),
                Self::Primary => theme.primary_hover,
                Self::Ghost => theme.accent.opacity(alpha::GHOST_HOVER),
            },
            cx,
        )
    }

    fn pressed(self, cx: &App) -> Paint {
        let theme = cx.theme();
        self.fill(
            match self {
                Self::Plain | Self::Ghost => theme.button_active,
                Self::Outline => theme.input.opacity(alpha::FIELD_PRESSED),
                Self::Primary => theme.primary_active,
            },
            cx,
        )
    }

    fn disabled(self, cx: &App) -> Paint {
        let theme = cx.theme();
        let text = theme.muted_foreground.opacity(alpha::DISABLED);
        match self {
            Self::Plain | Self::Outline => (
                theme.input_background.opacity(alpha::DISABLED),
                theme.input.opacity(alpha::DISABLED),
                text,
            ),
            Self::Primary => {
                let fill = theme.primary.opacity(alpha::DISABLED_FILL);
                (fill, fill, text)
            }
            Self::Ghost => (transparent_black(), transparent_black(), text),
        }
    }
}

fn paint<S: Styled>(element: S, (bg, border, text): Paint) -> S {
    element.bg(bg).border_color(border).text_color(text)
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    base: gpui_base::Button,
    look: Look,
    size: Size,
    icon: Option<Icon>,
    label: Option<SharedString>,
    accessibility_label: Option<SharedString>,
    tooltip: Option<SharedString>,
    children: Vec<AnyElement>,
    caret: bool,
    disabled: bool,
    selected: bool,
    open: bool,
    toggled: Option<bool>,
    expanded: Option<bool>,
    tab_stop: bool,
    focus: Option<FocusHandle>,
    on_click: Option<OnClick>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        let id = id.into();
        Self {
            base: gpui_base::Button::new(id.clone()),
            id,
            look: Look::default(),
            size: Size::default(),
            icon: None,
            label: None,
            accessibility_label: None,
            tooltip: None,
            children: Vec::new(),
            caret: false,
            disabled: false,
            selected: false,
            open: false,
            toggled: None,
            expanded: None,
            tab_stop: true,
            focus: None,
            on_click: None,
        }
    }

    /// Dresses a button that already knows what it does.
    pub(super) fn from_base(id: impl Into<ElementId>, base: gpui_base::Button) -> Self {
        Self { base, ..Self::new(id) }
    }

    pub fn primary(mut self) -> Self {
        self.look = Look::Primary;
        self
    }

    pub fn ghost(mut self) -> Self {
        self.look = Look::Ghost;
        self
    }

    pub fn outline(mut self) -> Self {
        self.look = Look::Outline;
        self
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The name for screen readers when the visible text does not say enough.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn tooltip(mut self, text: impl Into<SharedString>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Shows an arrow: the button opens a menu.
    pub fn dropdown_caret(mut self, caret: bool) -> Self {
        self.caret = caret;
        self
    }

    /// For buttons that stay on until they are pressed again.
    pub fn toggled(mut self, toggled: bool) -> Self {
        self.toggled = Some(toggled);
        self
    }

    pub(super) fn aria_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    pub(super) fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
    }

    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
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

impl Sizable for Button {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl Disableable for Button {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Selectable for Button {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }

    fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    fn is_open(&self) -> bool {
        self.open
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl InteractiveElement for Button {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl RenderOnce for Button {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = self.look;
        let size = self.size;
        // What the caller sets wins over every state.
        let own_style = self.base.style().clone();
        let selected = self.selected || self.open;
        let focus = self.focus.unwrap_or_else(|| {
            window
                .use_keyed_state(self.id, cx, |_, cx| cx.focus_handle())
                .read(cx)
                .clone()
        });
        let focused = is_focus_visible(&focus, window);
        let icon_only = self.label.is_none() && self.children.is_empty();
        let radius = cx.theme().radius;
        let normal = look.normal(cx);
        let (hovered, pressed) = (look.hovered(cx), look.pressed(cx));
        let (chosen, disabled) = (look.pressed(cx), look.disabled(cx));

        let (name, description) = match self.accessibility_label.or_else(|| self.label.clone()) {
            Some(name) => (Some(name), self.tooltip.clone()),
            None => (self.tooltip.clone(), None),
        };
        let height = match size {
            Size::XSmall => control::XS,
            Size::Small => control::SM,
            _ => control::MD,
        };
        let content = h_flex()
            .id("label")
            .size_full()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .justify_center()
            .control_text(size)
            .gap(if size == Size::Medium { space::X2 } else { space::X1 })
            .when_some(self.icon, |view, icon| view.child(icon.with_size(size)))
            .when_some(self.label, |view, label| {
                view.child(div().min_w_0().whitespace_nowrap().text_ellipsis().child(label))
            })
            .children(self.children)
            .when(self.caret, |view| {
                view.justify_between().child(
                    Icon::new(IconName::ChevronDown)
                        .with_size(size)
                        .text_color(normal.2.opacity(0.75)),
                )
            });

        self.base
            .cursor_default()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .map(|view| {
                if icon_only {
                    view.size(height)
                } else {
                    view.h(height).px(match size {
                        Size::XSmall => space::X1,
                        Size::Small => space::X2,
                        _ => space::X2_5,
                    })
                }
            })
            .rounded(radius)
            .when(matches!(look, Look::Plain | Look::Outline), |view| view.border_1())
            .when(!self.disabled && !selected, |view| {
                paint(view, normal)
                    .active(move |style| paint(style, pressed))
                    .hover(move |style| paint(style, hovered))
            })
            .line_height(relative(text::CONTROL_LINE))
            .refine_style(&own_style)
            .selected(selected)
            .disabled(self.disabled)
            .styles(|styles| {
                styles
                    .selected(|style| paint(style, chosen).refine_style(&own_style))
                    .disabled(|style| paint(style, disabled).refine_style(&own_style))
            })
            .when_some(name, |view, name| view.accessibility_label(name))
            .when_some(description, |view, text| view.aria_description(text))
            .when_some(self.toggled, |view, on| {
                view.aria_toggled(if on { Toggled::True } else { Toggled::False })
            })
            .when_some(self.expanded, |view, expanded| view.aria_expanded(expanded))
            .track_focus(&focus)
            .tab_stop(self.tab_stop)
            .child(content)
            .when(!self.disabled, |view| {
                // A press neither moves the focus nor starts selecting text.
                view.on_any_mouse_down(|event, window, cx| {
                    window.prevent_default();
                    if event.button == MouseButton::Left {
                        GlobalState::suppress_text_selection(cx);
                    }
                })
            })
            .when_some(self.on_click, |view, on_click| {
                view.on_click(move |event, window, cx| on_click(event, window, cx))
            })
            .when_some(self.tooltip, |view, text| view.hint(text))
            .when(focused, |view| view.focus_mark(window, cx))
    }
}
