//! Single-line text fields. `gpui-base` edits the text: typing, input methods,
//! selection, undo and clipboard; the frame, the buttons and the menu are drawn here.
//!
//! The look follows GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _, Button, Icon, IconName, Sizable, Size, native_menu,
    style::ThemeStyled as _,
    tokens::{alpha, control, space, text},
};
use crate::language::tr;
use gpui::{
    AnyElement, App, ElementId, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, RenderOnce, Role, SharedString, StyleRefinement, Styled,
    Window, div, prelude::FluentBuilder as _, px,
};
use gpui_base::{
    Disableable, InputBase, StyledExt as _, h_flex,
    input::{
        Copy, Cut, InputAccessibility, InputContextMenuCapabilities, InputEditorStyle, Paste,
        SelectAll,
    },
};
pub use gpui_base::input::{InputEvent, InputState, TextareaState as TextAreaState};
use std::rc::Rc;

#[derive(IntoElement)]
pub struct Input {
    id: Option<ElementId>,
    state: Entity<InputState>,
    style: StyleRefinement,
    size: Size,
    prefix: Option<AnyElement>,
    label: Option<SharedString>,
    frame: bool,
    cleanable: bool,
    mask_toggle: bool,
    password: bool,
    disabled: bool,
}

impl Input {
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            id: None,
            state: state.clone(),
            style: StyleRefinement::default(),
            size: Size::default(),
            prefix: None,
            label: None,
            frame: true,
            cleanable: false,
            mask_toggle: false,
            password: false,
            disabled: false,
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = Some(id.into());
        self
    }

    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    /// The name for screen readers; the placeholder by default.
    pub fn aria_label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Fields inside a surface of their own do without frame and fill.
    pub(super) fn frame(mut self, frame: bool) -> Self {
        self.frame = frame;
        self
    }

    /// Shows a button that empties the field.
    pub fn cleanable(mut self) -> Self {
        self.cleanable = true;
        self
    }

    /// Shows a button that reveals the hidden text.
    pub fn mask_toggle(mut self) -> Self {
        self.mask_toggle = true;
        self
    }

    /// Never tells screen readers or the system what is in the field.
    pub fn password(mut self) -> Self {
        self.password = true;
        self
    }
}

impl Sizable for Input {
    fn with_size(mut self, size: impl Into<Size>) -> Self {
        self.size = size.into();
        self
    }
}

impl Disableable for Input {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl Styled for Input {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

fn edit_menu(can: InputContextMenuCapabilities) -> Vec<native_menu::Entry> {
    let item = |label, enabled, action| {
        Some(native_menu::Item { label, enabled, action })
    };
    vec![
        item(tr("Cut"), can.is_editable() && can.is_copyable(), Box::new(Cut)),
        item(tr("Copy"), can.is_copyable(), Box::new(Copy)),
        item(tr("Paste"), can.is_editable(), Box::new(Paste)),
        None,
        item(tr("Select all"), true, Box::new(SelectAll)),
    ]
}

impl RenderOnce for Input {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (foreground, muted, border) = (theme.foreground, theme.muted_foreground, theme.input);
        let style = InputEditorStyle {
            foreground,
            muted_foreground: muted,
            background: theme.background,
            border: theme.border,
            selection: theme.selection,
            caret: theme.caret,
            ..Default::default()
        };
        let (radius, ring) = (theme.radius, theme.ring);
        let hovered = border.blend(foreground.opacity(alpha::LIFT));
        let fill = if self.disabled {
            theme.input_background.opacity(alpha::DISABLED)
        } else {
            theme.input_background
        };
        let Self { state, disabled, password, .. } = self;
        let label = self.label;
        state.update(cx, |state, cx| {
            state.install_token_presentation(None, None, password);
            state.set_editor_style(style);
            state.set_disabled(disabled, cx);
            state.on_context_menu(Rc::new(|_, can, position, window, cx| {
                native_menu::show(edit_menu(can), position, window, cx);
            }));
            let shown = state.presentation();
            let placeholder = Some(shown.placeholder().clone()).filter(|text| !text.is_empty());
            let role = if password || shown.is_masked() {
                Role::PasswordInput
            } else {
                Role::TextInput
            };
            state.set_accessibility(
                InputAccessibility::new(Some(role))
                    .with_label(label.or_else(|| placeholder.clone()))
                    .with_placeholder(placeholder)
                    .with_value_exposed(!password),
            );
        });
        let id = state.entity_id();
        let own_focus = window
            .use_keyed_state(("input-frame-focus", id), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        let focus = state.focus_handle(cx);
        #[cfg(all(target_os = "macos", not(test)))]
        if focus.is_focused(window) && !disabled {
            gpui_base::input::set_text_content_type(window, password.then_some("password"));
        }
        let focused = !disabled
            && (state.read(cx).has_selection_focus(window, cx)
                || own_focus.contains_focused(window, cx));
        let small = matches!(self.size, Size::Small | Size::XSmall);
        let (padding, gap) = if small { (px(8.), px(4.)) } else { (px(10.), px(6.)) };
        let masked = state.read(cx).presentation().is_masked();
        let show_clear = self.cleanable && !disabled && !state.read(cx).value().is_empty();
        let buttons = (self.mask_toggle || show_clear).then(|| {
            h_flex()
                .id("suffix")
                .gap(gap)
                .cursor_default()
                .when(disabled, |view| view.opacity(alpha::DISABLED))
                .when(self.mask_toggle, |view| {
                    let state = state.clone();
                    let (icon, name) = if masked {
                        (IconName::Eye, tr("Show password"))
                    } else {
                        (IconName::EyeOff, tr("Hide password"))
                    };
                    view.child(
                        Button::new("toggle-mask")
                            .icon(icon)
                            .mr(-space::X1)
                            .accessibility_label(name)
                            .xsmall()
                            .ghost()
                            .tab_stop(false)
                            .on_click(move |_, window, cx| {
                                state.update(cx, |state, cx| state.toggle_masked(window, cx));
                            }),
                    )
                })
                .when(show_clear, |view| {
                    let state = state.clone();
                    view.child(
                        Button::new("clean")
                            .icon(Icon::new(IconName::Close).text_color(muted))
                            .accessibility_label(tr("Clear text"))
                            .xsmall()
                            .ghost()
                            .tab_stop(false)
                            .on_click(move |_, window, cx| {
                                state.update(cx, |state, cx| {
                                    state.clean(window, cx);
                                    state.focus(window, cx);
                                });
                            }),
                    )
                })
        });
        let framed = self.frame;
        InputBase::new(self.id.unwrap_or(ElementId::from(("input", id))))
            .semantic_owner(id)
            .focused(focused)
            .disabled(disabled)
            .track_focus(&own_focus)
            .map(|view| {
                if disabled {
                    view.capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                } else {
                    // A press beside the text focuses it too.
                    let state = state.clone();
                    view.on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        if !window.default_prevented() {
                            if !focus.is_focused(window) {
                                state.update(cx, |state, cx| state.focus(window, cx));
                            }
                            window.prevent_default();
                        }
                    })
                }
            })
            .flex()
            .items_center()
            .size_full()
            .relative()
            .line_height(text::LINE)
            .text_size(text::SM)
            .text_color(foreground)
            .h(if small { control::SM } else { control::MD })
            .px(padding)
            .py(space::X1)
            .gap(gap)
            .when(framed, |view| {
                view.bg(fill).rounded(radius).border_1().border_color(border)
            })
            .refine_style(&self.style)
            .when(framed && !disabled && !focused, |view| {
                view.hover(move |style| style.border_color(hovered))
            })
            .when(focused && framed, |view| {
                view.styles(|styles| {
                    styles.focused(|style| style.border_1().border_color(ring))
                })
                .focus_mark(window, cx)
            })
            .children(self.prefix.map(|prefix| {
                div().when(disabled, |view| view.opacity(alpha::DISABLED)).child(prefix)
            }))
            .child(state)
            .children(buttons)
    }
}

/// Several lines of text that fill the space they are given.
#[derive(IntoElement)]
pub struct TextArea {
    state: Entity<TextAreaState>,
    label: SharedString,
}

impl TextArea {
    /// `label` is the name for screen readers.
    pub fn new(state: &Entity<TextAreaState>, label: impl Into<SharedString>) -> Self {
        Self { state: state.clone(), label: label.into() }
    }
}

impl RenderOnce for TextArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let style = InputEditorStyle {
            foreground: theme.foreground,
            muted_foreground: theme.muted_foreground,
            background: theme.background,
            border: theme.border,
            selection: theme.selection,
            caret: theme.caret,
            ..Default::default()
        };
        let (fill, radius, ring, border) =
            (theme.input_background, theme.radius, theme.ring, theme.input);
        let foreground = theme.foreground;
        self.state.update(cx, |state, _| {
            state.set_editor_style(style);
            state.on_context_menu(Rc::new(|_, can, position, window, cx| {
                native_menu::show(edit_menu(can), position, window, cx);
            }));
            state.set_accessibility(
                InputAccessibility::new(Some(Role::MultilineTextInput)).with_label(Some(self.label)),
            );
        });
        let focused = self.state.focus_handle(cx).is_focused(window);
        div()
            .size_full()
            .overflow_hidden()
            .line_height(text::LINE)
            .text_size(text::SM)
            .text_color(foreground)
            .px(space::X2)
            .py(space::X1)
            .bg(fill)
            .rounded(radius)
            .border_1()
            .border_color(if focused { ring } else { border })
            .child(self.state)
    }
}
