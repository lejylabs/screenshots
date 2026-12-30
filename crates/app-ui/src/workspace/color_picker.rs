//! Choosing a color with the pointer or the arrow keys: a field for saturation and brightness
//! and a strip for the hue.
use super::*;
use gpui::{
    Bounds, EventEmitter, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Role, canvas, linear_color_stop, linear_gradient, relative,
};

const MARK: Pixels = px(12.);

/// All parts lie between 0 and 1. Unlike RGB this keeps the hue of gray and black.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsv {
    hue: f32,
    saturation: f32,
    value: f32,
}

impl Hsv {
    fn from_rgb(color: u32) -> Self {
        let [red, green, blue] =
            [16, 8, 0].map(|shift| ((color >> shift) & 0xff) as f32 / 255.);
        let value = red.max(green).max(blue);
        let range = value - red.min(green).min(blue);
        let hue = if range == 0. {
            0.
        } else if value == red {
            ((green - blue) / range).rem_euclid(6.)
        } else if value == green {
            (blue - red) / range + 2.
        } else {
            (red - green) / range + 4.
        };
        Self { hue: hue / 6., saturation: if value == 0. { 0. } else { range / value }, value }
    }

    fn rgb(self) -> u32 {
        let part = |offset: f32| {
            let place = (offset + self.hue * 6.).rem_euclid(6.);
            let away = place.min(4. - place).clamp(0., 1.);
            let part = self.value * (1. - self.saturation * away);
            (part * 255.).round() as u32
        };
        part(5.) << 16 | part(3.) << 8 | part(1.)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Area {
    Shade,
    Hue,
}

/// A person chose this color; [`ColorPicker::show`] does not report one.
pub(crate) struct ColorPicked {
    pub(crate) color: u32,
    /// Still the same drag or held key as the color before it.
    pub(crate) same_change: bool,
}

pub(crate) struct ColorPicker {
    changing: bool,
    color: Hsv,
    dragged: Option<Area>,
    focus: [FocusHandle; 2],
    label: gpui::SharedString,
}

impl EventEmitter<ColorPicked> for ColorPicker {}

impl ColorPicker {
    pub(crate) fn new(color: u32, label: gpui::SharedString, cx: &mut Context<Self>) -> Self {
        let focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        Self { changing: false, color: Hsv::from_rgb(color), dragged: None, focus, label }
    }

    pub(super) fn show(&mut self, color: u32, label: gpui::SharedString, cx: &mut Context<Self>) {
        self.label = label;
        if self.color.rgb() != color {
            let new = Hsv::from_rgb(color);
            // Gray has no hue; the strip stays where it was.
            let hue = if new.saturation == 0. { self.color.hue } else { new.hue };
            self.color = Hsv { hue, ..new };
        }
        cx.notify();
    }

    fn pick(&mut self, color: Hsv, cx: &mut Context<Self>) {
        let before = self.color.rgb();
        self.color = color;
        if color.rgb() != before {
            let same_change = std::mem::replace(&mut self.changing, true);
            cx.emit(ColorPicked { color: color.rgb(), same_change });
        }
        cx.notify();
    }

    fn drag(
        &mut self,
        area: Area,
        at: gpui::Point<Pixels>,
        bounds: Bounds<Pixels>,
        cx: &mut Context<Self>,
    ) {
        let x = ((at.x - bounds.left()) / bounds.size.width).clamp(0., 1.);
        let y = ((at.y - bounds.top()) / bounds.size.height).clamp(0., 1.);
        let color = match area {
            Area::Shade => Hsv { saturation: x, value: 1. - y, ..self.color },
            Area::Hue => Hsv { hue: x, ..self.color },
        };
        self.pick(color, cx);
    }

    fn key(&mut self, area: Area, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let held = event.keystroke.modifiers;
        if held.control || held.alt || held.platform || held.function {
            return;
        }
        let (x, y) = match event.keystroke.key.as_str() {
            "left" => (-1., 0.),
            "right" => (1., 0.),
            "up" => (0., 1.),
            "down" => (0., -1.),
            _ => return,
        };
        let step = if held.shift { 10. } else { 1. };
        let color = match area {
            Area::Shade => Hsv {
                saturation: (self.color.saturation + x * step / 100.).clamp(0., 1.),
                value: (self.color.value + y * step / 100.).clamp(0., 1.),
                ..self.color
            },
            Area::Hue => {
                Hsv { hue: (self.color.hue + (x + y) * step / 360.).clamp(0., 1.), ..self.color }
            }
        };
        self.changing &= event.is_held;
        self.pick(color, cx);
        cx.stop_propagation();
    }

    /// What both areas share: focus, keys and a drag that goes on outside of them.
    fn area(
        &self,
        area: Area,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl StatefulInteractiveElement + Styled + ParentElement + IntoElement + use<> {
        let focus = &self.focus[area as usize];
        let colors = cx.theme().colors;
        let border = if focus.is_focused(window) { colors.ring } else { colors.border };
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let (seen, dragged, picker) = (bounds.clone(), self.dragged == Some(area), cx.entity());
        div()
            .id(if area == Area::Shade { "color-shade" } else { "color-hue" })
            .test_support()
            .role(Role::Slider)
            .track_focus(focus)
            .relative()
            .w_full()
            .border_1()
            .border_color(border)
            .cursor_crosshair()
            .on_key_down(cx.listener(move |this, event, _, cx| this.key(area, event, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus[area as usize], cx);
                    this.dragged = Some(area);
                    this.changing = false;
                    this.drag(area, event.position, bounds.get(), cx);
                }),
            )
            .child(
                canvas(
                    move |bounds, _, _| seen.set(bounds),
                    move |bounds, (), window, _| {
                        if !dragged {
                            return;
                        }
                        let moved = picker.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase.capture() {
                                moved.update(cx, |this, cx| {
                                    if event.pressed_button == Some(MouseButton::Left) {
                                        this.drag(area, event.position, bounds, cx);
                                    } else {
                                        this.dragged = None;
                                        cx.notify();
                                    }
                                });
                            }
                        });
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                            if phase.capture() {
                                picker.update(cx, |this, cx| {
                                    this.dragged = None;
                                    cx.notify();
                                });
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
    }

    /// White inside black, so it is seen on every color.
    fn mark(color: u32) -> gpui::Div {
        div()
            .absolute()
            .size(MARK)
            .ml(-MARK / 2.)
            .rounded_full()
            .border_1()
            .border_color(gpui::black())
            .child(
                div()
                    .size_full()
                    .rounded_full()
                    .border_2()
                    .border_color(gpui::white())
                    .bg(rgb(color)),
            )
    }
}

impl Render for ColorPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Hsv { hue, saturation, value } = self.color;
        let pure = |hue: f32| rgb(Hsv { hue, saturation: 1., value: 1. }.rgb());
        let fade = |angle, color: gpui::Hsla| {
            div().absolute().size_full().bg(linear_gradient(
                angle,
                linear_color_stop(color, 0.),
                linear_color_stop(color.opacity(0.), 1.),
            ))
        };
        let percent = |part: f32| (part * 100.).round();
        let shade = self
            .area(Area::Shade, window, cx)
            .aria_label(format!("{}: {}", self.label, tr("Saturation and brightness")))
            .aria_value(format!("{} % · {} %", percent(saturation), percent(value)))
            .h(px(130.))
            .bg(pure(hue))
            .child(fade(90., gpui::white()))
            .child(fade(0., gpui::black()))
            .child(
                Self::mark(self.color.rgb())
                    .mt(-MARK / 2.)
                    .left(relative(saturation))
                    .top(relative(1. - value)),
            );
        let strip = self
            .area(Area::Hue, window, cx)
            .aria_label(format!("{}: {}", self.label, tr("Hue")))
            .aria_numeric_value(f64::from((hue * 360.).round()))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(360.)
            .h(px(16.))
            .flex()
            .children((0..6).map(|part| {
                let part = part as f32;
                div().flex_1().h_full().bg(linear_gradient(
                    90.,
                    linear_color_stop(pure(part / 6.), 0.),
                    linear_color_stop(pure((part + 1.) / 6.), 1.),
                ))
            }))
            .child(Self::mark(Hsv { hue, saturation: 1., value: 1. }.rgb()).top(px(1.)).left(relative(hue)));
        div().flex().flex_col().gap_2().child(shade).child(strip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_survive_the_way_through_hue_and_back() {
        for color in (0..=0xff_ffff).step_by(97).chain([0, 0xffffff, 0xff0000, 0x00ff00, 0x0000ff]) {
            assert_eq!(Hsv::from_rgb(color).rgb(), color, "{color:06x}");
        }
        assert_eq!(Hsv { hue: 1., saturation: 1., value: 1. }.rgb(), 0xff0000);
        assert_eq!(Hsv { hue: 0.5, saturation: 1., value: 1. }.rgb(), 0x00ffff);
    }
}
