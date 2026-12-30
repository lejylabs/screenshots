//! The bar along the top of a window: moves it and holds its buttons.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{ActiveTheme as _, Icon, IconName, Sizable as _, tokens, window_border};
use crate::language::tr;
#[cfg(target_os = "linux")]
use gpui::Subscription;
use gpui::{
    AnyElement, App, Background, Corners, Decorations, Div, Hsla, InteractiveElement as _,
    IntoElement, MAX_BUTTONS_PER_SIDE, MouseButton, MouseMoveEvent, ParentElement, Pixels,
    RenderOnce, Rgba, Role, Stateful, StatefulInteractiveElement as _, StyleRefinement, Styled,
    TitlebarOptions, Window, WindowButton, WindowControlArea, WindowOptions, div,
    linear_color_stop, linear_gradient, point, prelude::FluentBuilder as _, px, rems,
};
use gpui_base::{
    GlobalState, InteractiveElementExt as _, StyledExt as _, TestSupportExt as _, TextSelection,
    h_flex,
};

pub const HEIGHT: Pixels = tokens::control::TITLE_BAR;
/// macOS draws its buttons in this space.
const LEFT_PADDING: Pixels = px(if cfg!(target_os = "macos") { 80. } else { 12. });

/// The bar gets a little closer to the window color toward its top.
fn background(title_bar: Hsla, background: Hsla) -> Background {
    let (bar, window) = (title_bar.to_rgb(), background.to_rgb());
    let mix = |bar: f32, window: f32| bar * 0.55 + window * 0.45;
    let top = Hsla::from(Rgba {
        r: mix(bar.r, window.r),
        g: mix(bar.g, window.g),
        b: mix(bar.b, window.b),
        a: mix(bar.a, window.a),
    });
    linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(title_bar, 1.),
    )
}

#[derive(IntoElement, Default)]
pub struct TitleBar {
    style: StyleRefinement,
    children: Vec<AnyElement>,
    middle: Option<AnyElement>,
}

impl TitleBar {
    pub fn new() -> Self {
        Self::default()
    }

    /// In the middle of the window, however much room the window buttons take at one side.
    pub fn middle(mut self, element: impl IntoElement) -> Self {
        self.middle = Some(element.into_any_element());
        self
    }

    pub fn title_bar_options() -> TitlebarOptions {
        TitlebarOptions {
            title: None,
            appears_transparent: true,
            traffic_light_position: Some(point(px(9.), px(9.))),
        }
    }

    /// Options for a window that draws this bar.
    pub fn window_options() -> WindowOptions {
        WindowOptions {
            titlebar: Some(Self::title_bar_options()),
            app_owns_titlebar_drag: true,
            ..Default::default()
        }
    }
}

impl Styled for TitleBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for TitleBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

type Buttons = [Option<WindowButton>; MAX_BUTTONS_PER_SIDE];

/// The buttons left and right of the bar; Linux desktops let the user choose.
fn button_layout(_cx: &App) -> (Buttons, Buttons) {
    #[cfg(target_os = "linux")]
    {
        let layout = _cx
            .button_layout()
            .unwrap_or_else(gpui::WindowButtonLayout::linux_default);
        (layout.left, layout.right)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let all = [
            WindowButton::Minimize,
            WindowButton::Maximize,
            WindowButton::Close,
        ];
        ([None; MAX_BUTTONS_PER_SIDE], all.map(Some))
    }
}

fn window_button(button: WindowButton, corners: Corners<Pixels>, window: &Window, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let (id, name, icon, area) = match button {
        WindowButton::Minimize => (
            "minimize",
            tr("Minimize"),
            IconName::WindowMinimize,
            WindowControlArea::Min,
        ),
        WindowButton::Maximize if window.is_maximized() => (
            "restore",
            tr("Restore"),
            IconName::WindowRestore,
            WindowControlArea::Max,
        ),
        WindowButton::Maximize => (
            "maximize",
            tr("Maximize"),
            IconName::WindowMaximize,
            WindowControlArea::Max,
        ),
        WindowButton::Close => (
            "close",
            tr("Close"),
            IconName::WindowClose,
            WindowControlArea::Close,
        ),
    };
    let (text, hover, active) = if button == WindowButton::Close {
        (theme.danger_foreground, theme.danger, theme.danger_active)
    } else {
        (theme.foreground, theme.button_hover, theme.button_active)
    };
    div()
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(name)
        .flex()
        .w(HEIGHT)
        .h_full()
        .flex_shrink_0()
        .justify_center()
        .content_center()
        .items_center()
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .hover(move |style| style.bg(hover).text_color(text))
        .active(move |style| style.bg(active).text_color(text))
        .when(cfg!(target_os = "windows"), |view| {
            view.window_control_area(area)
        })
        .when(cfg!(target_os = "linux"), |view| {
            view.on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                match button {
                    WindowButton::Minimize => window.minimize_window(),
                    WindowButton::Maximize => window.zoom_window(),
                    WindowButton::Close => window.remove_window(),
                }
            })
        })
        .child(Icon::new(icon).small())
}

fn window_buttons(
    id: &'static str,
    buttons: Buttons,
    corners: Corners<Pixels>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let drawn_by_system = cfg!(target_os = "macos")
        || cfg!(target_os = "linux")
            && !matches!(window.window_decorations(), Decorations::Client { .. });
    if drawn_by_system {
        return div().id(id);
    }
    let supported = window.window_controls();
    let buttons: Vec<_> = buttons
        .into_iter()
        .flatten()
        .filter(|button| match button {
            WindowButton::Minimize => supported.minimize,
            WindowButton::Maximize => supported.maximize,
            WindowButton::Close => true,
        })
        .collect();
    let last = buttons.len().saturating_sub(1);
    h_flex()
        .id(id)
        .flex_shrink_0()
        .h_full()
        .children(buttons.into_iter().enumerate().map(|(ix, button)| {
            let corner = |outer: bool, radius| if outer { radius } else { px(0.) };
            let corners = Corners {
                top_left: corner(ix == 0, corners.top_left),
                top_right: corner(ix == last, corners.top_right),
                ..Default::default()
            };
            window_button(button, corners, window, cx)
        }))
}

struct DragState {
    should_move: bool,
    #[cfg(target_os = "linux")]
    _button_layout: Subscription,
}

impl RenderOnce for TitleBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let linux = cfg!(target_os = "linux");
        let macos = cfg!(target_os = "macos");
        let state = window.use_state(cx, |_window, _cx| DragState {
            should_move: false,
            #[cfg(target_os = "linux")]
            _button_layout: _cx.observe_button_layout_changed(_window, |_, _, cx| cx.notify()),
        });
        let theme = cx.theme();
        let radii = window_border::window_corner_radii(window, cx);
        let (left, right) = button_layout(cx);
        let client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });
        let fullscreen_inset = if window.is_fullscreen() && !linux {
            rems(0.75).to_pixels(window.rem_size())
        } else {
            px(0.)
        };
        let left_corner = Corners {
            top_left: (radii.top_left - LEFT_PADDING).max(px(0.)),
            ..Default::default()
        };
        let right_corner = Corners {
            top_right: radii.top_right,
            ..Default::default()
        };

        div().flex_shrink_0().child(
            h_flex()
                .id("title-bar")
                .justify_between()
                .h(HEIGHT)
                .pl(LEFT_PADDING + fullscreen_inset)
                .rounded_tl(radii.top_left)
                .rounded_tr(radii.top_right)
                .border_b_1()
                .border_color(theme.title_bar_border)
                .bg(background(theme.title_bar, theme.background))
                .text_color(theme.foreground)
                .refine_style(&self.style)
                .when(linux, |bar| {
                    bar.on_double_click(|_, window, _| window.zoom_window())
                })
                .when(macos, |bar| {
                    bar.on_double_click(|_, window, _| window.titlebar_double_click())
                })
                .test_support()
                .on_mouse_down_out(
                    window.listener_for(&state, |state, _, _, _| state.should_move = false),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    window.listener_for(&state, |state, _, window, cx| {
                        state.should_move = !window.default_prevented();
                        GlobalState::suppress_text_selection(cx);
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    window.listener_for(&state, |state, _, _, _| state.should_move = false),
                )
                .on_mouse_move(window.listener_for(
                    &state,
                    |state, event: &MouseMoveEvent, window, cx| {
                        let pressed = event.pressed_button == Some(MouseButton::Left);
                        if std::mem::take(&mut state.should_move) && pressed {
                            TextSelection::end(window, cx);
                            cx.stop_active_drag(window);
                            window.start_window_move();
                        }
                    },
                ))
                .when(linux, |bar| {
                    bar.child(
                        window_buttons("window-controls-start", left, left_corner, window, cx)
                            .test_support(),
                    )
                })
                .child(
                    h_flex()
                        .id("bar")
                        .h_full()
                        .justify_between()
                        .flex_shrink_0()
                        .flex_1()
                        .window_control_area(WindowControlArea::Drag)
                        .when(linux && window.is_fullscreen(), |bar| bar.pl(rems(0.75)))
                        .when(linux && client_decorated, |bar| {
                            bar.child(div().top_0().left_0().absolute().size_full().on_mouse_down(
                                MouseButton::Right,
                                |event, window, _| window.show_window_menu(event.position),
                            ))
                        })
                        .children(self.children),
                )
                .child(
                    window_buttons("window-controls", right, right_corner, window, cx)
                        .test_support(),
                )
                .children(self.middle.map(|middle| {
                    // Occluded, or the drag area below would turn a click into a window move.
                    h_flex()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .justify_center()
                        .child(div().flex_none().occlude().child(middle))
                })),
        )
    }
}
