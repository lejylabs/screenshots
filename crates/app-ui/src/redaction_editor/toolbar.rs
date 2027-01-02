//! Compact editor chrome: one tool row, one contextual option row and the output actions.
use crate::language::tr;
use super::*;
use app_core::{ArrowKind, LineStyle};
use crate::ui::IconName as Glyph;
use crate::ui::Icon;

/// Values the frame already computed for the image; shared with the chrome.
#[derive(Clone, Copy)]
pub(super) struct ViewState {
    pub scale: f32,
    pub minimum: f32,
    pub maximum: f32,
    pub dpi: f32,
    pub size: [u32; 2],
}

const COLORS: [(&str, &str, u32); 7] = [
    ("frame-red", "Red", 0xef4444),
    ("frame-orange", "Orange", 0xf97316),
    ("frame-yellow", "Yellow", 0xfacc15),
    ("frame-green", "Green", 0x22c55e),
    ("frame-blue", "Blue", 0x3b82f6),
    ("frame-white", "White", 0xffffff),
    ("frame-black", "Black", 0),
];
const WIDTHS: [(&str, &str, u8); 4] = [
    ("stroke-width-1", "Width 1 px", 1),
    ("stroke-width-3", "Width 3 px", 3),
    ("stroke-width-6", "Width 6 px", 6),
    ("stroke-width-12", "Width 12 px", 12),
];
const LINE_STYLES: [(&str, &str, LineStyle); 3] = [
    ("line-solid", "Solid line", LineStyle::Solid),
    ("line-dashed", "Dashed line", LineStyle::Dashed),
    ("line-dotted", "Dotted line", LineStyle::Dotted),
];
const ARROW_KINDS: [(&str, &str, ArrowKind); 5] = [
    ("arrow-classic", "Simple arrow", ArrowKind::Classic),
    ("arrow-modern", "Arrow with a cut-in head", ArrowKind::Modern),
    ("arrow-double", "Arrow in both directions", ArrowKind::Double),
    ("arrow-open", "Arrow with an open head", ArrowKind::Open),
    ("arrow-measure", "Line with a bar at both ends", ArrowKind::Measure),
];
/// The last number is the radius in the small picture on the button.
const RADII: [(&str, &str, u8, u8); 3] = [
    ("corner-square", "Square corners", 0, 0),
    ("corner-round", "Round corners", 8, 3),
    ("corner-rounder", "Very round corners", 24, 7),
];
const NUMBER_STYLES: [(&str, &str, &str, NumberStyle); 5] = [
    ("number-digits", "1", "Numbers", NumberStyle::Digits),
    ("number-capital-letters", "A", "Capital letters", NumberStyle::CapitalLetters),
    ("number-small-letters", "a", "Small letters", NumberStyle::SmallLetters),
    ("number-capital-roman", "I", "Capital Roman numbers", NumberStyle::CapitalRoman),
    ("number-small-roman", "i", "Small Roman numbers", NumberStyle::SmallRoman),
];
const OPACITIES: [(&str, &str, &str, u8); 5] = [
    ("highlight-25", "25%", "Opacity 25%", 64),
    ("highlight-33", "33%", "Opacity 33%", 85),
    ("highlight-50", "50%", "Opacity 50%", 128),
    ("highlight-75", "75%", "Opacity 75%", 191),
    ("highlight-100", "100%", "Opacity 100%", 255),
];
const ERASER_WIDTHS: [(&str, &str, &str, u8); 3] = [
    ("eraser-width-16", "16", "Width 16 px", 16),
    ("eraser-width-32", "32", "Width 32 px", 32),
    ("eraser-width-64", "64", "Width 64 px", 64),
];
const LENS_ZOOMS: [(&str, &str, &str, u32); 3] = [
    ("lens-zoom-2", "2×", "Enlarge 2 times", 2),
    ("lens-zoom-3", "3×", "Enlarge 3 times", 3),
    ("lens-zoom-4", "4×", "Enlarge 4 times", 4),
];
const TEXT_SIZES: [(&str, &str, &str, u32); 3] = [
    ("text-size-16", "16", "Text size 16 px", 16),
    ("text-size-24", "24", "Text size 24 px", 24),
    ("text-size-36", "36", "Text size 36 px", 36),
];

/// The next size: larger steps for larger text, or a single pixel.
fn text_size_step(size: u32, larger: bool, exact: bool) -> u32 {
    let step = if exact { 1 } else { (size / 8).max(1) };
    let next = if larger { size + step } else { size.saturating_sub(step) };
    next.clamp(*crate::caption::TEXT_SIZES.start(), *crate::caption::TEXT_SIZES.end())
}

fn action(
    cx: &App,
    id: &'static str,
    glyph: Glyph,
    label: impl Into<gpui::SharedString>,
    disabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let label = label.into();
    Button::new(id)
        .ghost()
        .small()
        .accessibility_label(tr(label.clone()))
        .tooltip(tr(label))
        .disabled(disabled)
        .icon(
            Icon::new(glyph)
                .size(gpui::rems(1.))
                .text_color(if disabled {
                    cx.theme().muted_foreground.opacity(0.45)
                } else {
                    gpui::Hsla::from(rgb(crate::theme::current(cx).icon))
                }),
        )
        .on_click(on_click)
}

/// Same mark for every chosen tool or option.
fn chosen(cx: &App, button: Button, selected: bool) -> Button {
    let tint = crate::theme::current(cx).capture;
    button
        .selected(selected)
        .toggled(selected)
        .when(selected, |button| button.bg(rgba(tint << 8 | 0x40)))
}

fn choice(
    cx: &App,
    id: &'static str,
    label: &'static str,
    description: &'static str,
    selected: bool,
    disabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let button = Button::new(id)
        .ghost()
        .small()
        .label(tr(label))
        .accessibility_label(tr(description))
        .tooltip(tr(description))
        .disabled(disabled)
        .on_click(on_click);
    chosen(cx, button, selected)
}

fn color_swatch(
    cx: &App,
    id: &'static str,
    label: &'static str,
    color: u32,
    selected: bool,
    disabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let theme = crate::theme::current(cx);
    Button::new(id)
        .ghost()
        .small()
        .accessibility_label(tr(label))
        .tooltip(tr(label))
        .toggled(selected)
        .disabled(disabled)
        .w(px(26.))
        .px_0()
        .on_click(on_click)
        .child(
            div()
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(if selected {
                    rgb(theme.text)
                } else {
                    rgba(0x00000000)
                })
                .child(
                    div()
                        .size(px(14.))
                        .rounded_full()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(rgb(color)),
                ),
        )
}

/// The stroke itself instead of its number.
fn width_choice(
    cx: &App,
    id: &'static str,
    description: &'static str,
    width: u8,
    selected: bool,
    disabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let color = gpui::Hsla::from(rgb(crate::theme::current(cx).icon));
    let button = Button::new(id)
        .ghost()
        .small()
        .accessibility_label(tr(description))
        .tooltip(tr(description))
        .disabled(disabled)
        .on_click(on_click)
        .child(
            div()
                .w(px(18.))
                .h(px(f32::from(width)))
                .rounded_full()
                .bg(color.opacity(if disabled { 0.3 } else { 1. })),
        );
    chosen(cx, button, selected)
}

/// A small picture of what the mark will look like.
fn style_choice(
    cx: &App,
    id: &'static str,
    description: &'static str,
    picture: Vec<MarkPath>,
    selected: bool,
    disabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    let theme = crate::theme::current(cx);
    let color = if disabled { theme.border } else { theme.icon };
    let button = Button::new(id)
        .ghost()
        .small()
        .accessibility_label(tr(description))
        .tooltip(tr(description))
        .disabled(disabled)
        .on_click(on_click)
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    paint_mark(&picture, color, None, bounds.origin, 1., window)
                },
            )
            .w(px(PICTURE.0 as f32))
            .h(px(PICTURE.1 as f32)),
        );
    chosen(cx, button, selected)
}
const PICTURE: (u32, u32) = (22, 14);

fn arrow_picture(style: MarkStyle) -> Vec<MarkPath> {
    ArrowAnnotation {
        start: [0, PICTURE.1 / 2],
        end: [PICTURE.0 - 1, PICTURE.1 / 2],
        color: 0,
        width: 2,
        style,
    }
    .paths()
}

fn frame_picture(style: MarkStyle) -> Vec<MarkPath> {
    FrameAnnotation {
        area: PixelRegion { x: 2, y: 0, width: PICTURE.0 - 4, height: PICTURE.1 },
        color: 0,
        width: 2,
        filled: false,
        style,
    }
    .frame_paths()
}

fn separator(cx: &App) -> gpui::Div {
    div()
        .w(px(1.))
        .h(px(18.))
        .mx_1()
        .flex_none()
        .bg(rgb(crate::theme::current(cx).border))
}

pub(super) fn pill(cx: &App) -> gpui::Div {
    let theme = crate::theme::current(cx);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .p_1()
        .bg(rgb(theme.surface))
        .border_1()
        .border_color(rgb(theme.border))
        .rounded(px(theme.panel_radius))
        .shadow_md()
}

/// Full width below the title bar of a window of its own.
fn bar(cx: &App) -> gpui::Div {
    div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(2.))
        .px_3()
        .py_1()
        .bg(rgb(crate::theme::current(cx).sidebar))
}

impl RedactionEditor {
    /// Over a frozen display the tools float, in a window they are part of its frame.
    fn tool_row(&self, cx: &App) -> gpui::Div {
        if self.in_overlay() { pill(cx) } else { bar(cx) }
    }

    fn mark_count(&self) -> usize {
        self.edits.marks()
    }

    pub(super) fn unchanged(&self) -> bool {
        self.mark_count() == 0
            && self.edits.crop.is_none()
            && self.edits.orientation == BaseOrientation::default()
    }

    pub(super) fn output_blocked(&self) -> bool {
        (self.unchanged() && self.origin == EditorOrigin::Image)
            || self.drag.is_some()
            || self.text_draft.is_some()
            || self.text_loading
            || self.cuts_take_everything()
    }

    fn history_blocked(&self) -> bool {
        self.text_draft.is_some()
            || self.text_loading
            || self.blur_loading
            || self.pixelation_loading
    }

    /// Problems and running work; always shown because they change what the user can do.
    pub(crate) fn notice(&self) -> Option<String> {
        if let Some(error) = &self.text_error {
            return Some(error.clone());
        }
        if self.cuts_take_everything() {
            return Some("The strips cover the whole image. Remove one.".into());
        }
        if self.pen_limit_hit {
            return Some("Drawing limit reached. Remove marks to continue.".into());
        }
        if self.text_loading {
            return Some("Preparing text…".into());
        }
        if self.picture_loading {
            return Some("Preparing image…".into());
        }
        let effect = match self.tool {
            Tool::Pixelate => Some((
                "Pixelate",
                self.pixelation_loading || self.pending_effect == Some(Tool::Pixelate),
                self.pixelation_error.is_some(),
            )),
            Tool::Blur => Some((
                "Blur",
                self.blur_loading || self.pending_effect == Some(Tool::Blur),
                self.blur_error.is_some(),
            )),
            _ => None,
        };
        if let Some((name, loading, failed)) = effect {
            if loading {
                return Some(format!("Preparing {}…", name.to_lowercase()));
            }
            if failed {
                return Some(format!("{name} failed. Choose {name} again to retry."));
            }
        }
        if self.mark_count() >= 100 {
            return Some("100 marks reached. Remove one to add another.".into());
        }
        None
    }

    fn hint(&self) -> &'static str {
        match self.tool {
            Tool::Select if self.selected.is_some() => "Drag to move, arrow keys nudge",
            Tool::Select => "Click a mark to change it",
            Tool::Crop if self.finishes_on_release() => match self.confirm_mode() {
                OutputMode::SaveOnly => "Drag or click a window to save · Ctrl keeps it open",
                OutputMode::SaveAndCopy => {
                    "Drag or click a window to copy and save · Ctrl keeps it open"
                }
                _ => "Drag or click a window to copy · Ctrl keeps it open",
            },
            Tool::Crop if self.in_overlay() && self.edits.crop.is_none() => {
                "Drag an area or click a window"
            }
            Tool::Crop if self.edits.crop.is_some() => "Drag the edges to adjust",
            Tool::Crop => "Drag the area to keep · Shift for a square",
            Tool::Frame => "Drag a rectangle · Shift for a square",
            Tool::Ellipse => "Drag an ellipse · Shift for a circle",
            Tool::Line | Tool::Arrow => "Drag from start to end · Shift snaps to 45°",
            Tool::Pen => "Draw freehand",
            Tool::Text => "Click where the text should go",
            Tool::Balloon => "Drag from what you explain to where the text goes",
            Tool::Cut => "Drag along what to leave out; the rest moves together when you finish",
            Tool::Lens => "Drag over the detail to enlarge",
            Tool::Copy => "Drag over the part to copy, then move it",
            Tool::Sticker => "Choose one, then click where it goes",
            Tool::Eraser => "Paint over something in the color where you start · use Redact for secrets",
            Tool::Picture => "Choose an image to insert",
            Tool::Number => "Click to place the next step",
            Tool::Highlight => "Drag over what matters",
            Tool::Spotlight => "Drag an area to keep bright",
            Tool::Redact => "Drag to cover with solid black",
            Tool::Pixelate => "Drag to pixelate · use Redact for secrets",
            Tool::Blur => "Drag to blur · use Redact for secrets",
        }
    }

    pub(super) fn render_tools(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = crate::theme::current(cx);
        let tools = if self.in_overlay() {
            pill(cx)
        } else {
            div().flex_1().min_w_0().flex().flex_wrap().items_center().gap(px(2.))
        };
        let tools = tools
            .children(TOOLBAR_TOOLS.into_iter().filter(|(tool, ..)| {
                family(*tool).is_none_or(|family| FAMILIES[family][0] == *tool)
            }).map(|(tool, id, label, divided)| {
                // A family shows the tool that was used last.
                let (tool, id, label) = family(tool)
                    .and_then(|family| {
                        let used = self.family_tools[family];
                        TOOLBAR_TOOLS.into_iter().find(|(tool, ..)| *tool == used)
                    })
                    .map_or((tool, id, label), |(tool, id, label, _)| (tool, id, label));
                let label = if tool == Tool::Crop && self.in_overlay() {
                    "Select area (C)"
                } else {
                    label
                };
                let selected = self.tool == tool;
                div()
                    .flex()
                    .items_center()
                    .when(divided, |group| group.child(separator(cx)))
                    .child(chosen(
                        cx,
                        Button::new(id)
                            .ghost()
                            .small()
                            .accessibility_label(tr(label))
                            .tooltip(tr(label))
                            .icon(if selected {
                                tool_icon(cx, tool).text_color(rgb(theme.capture))
                            } else {
                                tool_icon(cx, tool)
                            })
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.select_tool(tool, cx)),
                            ),
                        selected,
                    ))
            }))
            .child(separator(cx))
            .child(action(
                cx,
                "redaction-undo",
                Glyph::Undo2,
                "Undo (Ctrl+Z)",
                self.edits.past.is_empty() || self.history_blocked(),
                cx.listener(|this, _, window, cx| this.change_history(false, window, cx)),
            ))
            .child(action(
                cx,
                "redaction-redo",
                Glyph::Redo2,
                "Redo (Ctrl+Y)",
                self.edits.undone.is_empty() || self.history_blocked(),
                cx.listener(|this, _, window, cx| this.change_history(true, window, cx)),
            ))
            .child(action(
                cx,
                "redaction-reset",
                Glyph::RotateCcw,
                "Remove all changes",
                self.history_blocked()
                    || (self.unchanged()
                        && self.edits.undone.is_empty()
                        && self.edits.past.is_empty()),
                cx.listener(|this, _, window, cx| this.reset_edits(window, cx)),
            ))
            .when(self.in_overlay(), |view| {
                view.child(action(
                    cx,
                    "move-overlay-toolbar",
                    Glyph::ArrowUpDown,
                    "Move toolbar",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.toolbar_bottom = !this.toolbar_bottom;
                        this.drag = None;
                        cx.notify();
                    }),
                ))
            })
            .child(action(
                cx,
                "redaction-cancel",
                Glyph::Close,
                "Cancel (Esc)",
                false,
                cx.listener(|this, _, _, cx| this.cancel(cx)),
            ));
        if self.in_overlay() {
            return tools;
        }
        // The main one at the edge, where the eye ends.
        let outputs = self.output_buttons(cx).into_iter().rev();
        bar(cx).pt_2().gap_2().child(tools).child(
            div().ml_auto().flex_none().flex().items_center().gap_1().children(outputs),
        )
    }

    /// Only options that apply to the current tool or selected mark.
    pub(super) fn render_options(&self, view: ViewState, cx: &mut Context<Self>) -> gpui::Div {
        let theme = crate::theme::current(cx);
        let selecting = self.tool == Tool::Select;
        let selected = self.selected.filter(|_| selecting);
        let locked = self.text_loading || self.text_draft.is_some() || self.drag.is_some();
        let spotlight = self.tool == Tool::Spotlight
            || matches!(selected, Some(Selected::Highlight(i))
                if self.edits.highlights.get(i).is_some_and(|mark| mark.outside));
        let color = match self.tool {
            Tool::Select => selected.and_then(|mark| self.edits.color(mark)),
            Tool::Spotlight => Some(self.spotlight_color),
            Tool::Crop
            | Tool::Cut
            | Tool::Copy
            | Tool::Sticker
            | Tool::Eraser
            | Tool::Redact
            | Tool::Pixelate
            | Tool::Blur => None,
            _ => Some(self.frame_color),
        };
        let stroke = match self.tool {
            Tool::Pen
            | Tool::Line
            | Tool::Frame
            | Tool::Ellipse
            | Tool::Arrow
            | Tool::Lens => Some(self.stroke_width),
            _ => selected.and_then(|mark| self.edits.stroke_width(mark)),
        };
        let filled = match self.tool {
            Tool::Frame | Tool::Ellipse => Some(self.shape_filled),
            _ => selected.and_then(|mark| self.edits.filled(mark)),
        };
        let style = match self.tool {
            Tool::Pen | Tool::Line | Tool::Frame | Tool::Ellipse | Tool::Arrow => {
                Some(self.mark_style)
            }
            _ => selected.and_then(|mark| self.edits.style(mark)),
        };
        let arrow = self.tool == Tool::Arrow || matches!(selected, Some(Selected::Arrow(_)));
        let frame = self.tool == Tool::Frame || matches!(selected, Some(Selected::Frame(_)));
        let opacity = match self.tool {
            Tool::Highlight => Some(self.highlight_opacity),
            Tool::Spotlight => Some(self.spotlight_opacity),
            _ => match selected {
                Some(Selected::Highlight(i)) => {
                    self.edits.highlights.get(i).map(|mark| mark.opacity)
                }
                _ => None,
            },
        };
        let zoom = match self.tool {
            Tool::Lens => Some(self.lens_zoom),
            _ => selected.and_then(|mark| self.edits.lens_zoom(mark)),
        };
        let text = matches!(self.tool, Tool::Text | Tool::Balloon | Tool::Number);
        let mut row = self
            .tool_row(cx)
            .px_2()
            .when(!self.in_overlay(), |row| row.px_3().border_b_1().border_color(rgb(theme.border)));
        if let Some(family) = family(self.tool) {
            row = row
                .children(FAMILIES[family].iter().map(|tool| {
                    let tool = *tool;
                    let label = TOOLBAR_TOOLS
                        .iter()
                        .find(|(other, ..)| *other == tool)
                        .map_or("", |(_, _, label, _)| *label);
                    let button = Button::new(("tool-kind", tool as usize))
                        .ghost()
                        .small()
                        .accessibility_label(tr(label))
                        .tooltip(tr(label))
                        .icon(tool_icon(cx, tool))
                        .on_click(cx.listener(move |this, _, _, cx| this.select_tool(tool, cx)));
                    chosen(cx, button, self.tool == tool)
                }))
                .child(separator(cx));
        }
        if let Some(current) = color {
            row = row.children(COLORS.map(|(id, label, color)| {
                color_swatch(
                    cx,
                    id,
                    label,
                    color,
                    current == color,
                    self.text_loading,
                    cx.listener(move |this, _, _, cx| {
                        this.color_picker = None;
                        this.use_color(color, spotlight, false, cx);
                    }),
                )
            }));
            let own = COLORS.iter().all(|(_, _, color)| *color != current);
            row = row.child(
                Button::new("frame-custom")
                    .ghost()
                    .small()
                    .accessibility_label(tr("Own color"))
                    .tooltip(tr("Own color"))
                    .toggled(own || self.color_picker.is_some())
                    .disabled(self.text_loading)
                    .icon(Icon::new(Glyph::Palette).size(gpui::rems(1.)).text_color(if own {
                        gpui::Hsla::from(rgb(current))
                    } else {
                        gpui::Hsla::from(rgb(theme.icon))
                    }))
                    .when(own || self.color_picker.is_some(), |button| {
                        button.bg(rgba(theme.capture << 8 | 0x40))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_color_picker(current, spotlight, window, cx)
                    })),
            );
        }
        // An erased place stays one: it keeps the wide strokes.
        let eraser = if self.tool == Tool::Eraser {
            Some(self.eraser_width)
        } else {
            stroke.filter(|width| *width > 12)
        };
        if let Some(current) = eraser {
            row = row.when(color.is_some(), |row| row.child(separator(cx))).children(
                ERASER_WIDTHS.map(|(id, label, description, width)| {
                    choice(
                        cx,
                        id,
                        label,
                        description,
                        current == width,
                        locked,
                        cx.listener(move |this, _, _, cx| {
                            this.eraser_width = width;
                            if let (Tool::Select, Some(mark)) = (this.tool, this.selected) {
                                this.edits.set_stroke_width(mark, width);
                            }
                            cx.notify();
                        }),
                    )
                }),
            );
        } else if let Some(current) = stroke {
            row = row
                .child(separator(cx))
                .children(WIDTHS.map(|(id, description, width)| {
                    width_choice(
                        cx,
                        id,
                        description,
                        width,
                        current == width && filled != Some(true),
                        filled == Some(true) || locked,
                        cx.listener(move |this, _, _, cx| {
                            this.stroke_width = width;
                            if let (Tool::Select, Some(mark)) = (this.tool, this.selected) {
                                this.edits.set_stroke_width(mark, width);
                            }
                            cx.notify();
                        }),
                    )
                }));
        }
        if let Some(current) = zoom {
            row = row
                .child(separator(cx))
                .children(LENS_ZOOMS.map(|(id, label, description, zoom)| {
                    choice(
                        cx,
                        id,
                        label,
                        description,
                        current == zoom,
                        locked,
                        cx.listener(move |this, _, _, cx| {
                            this.lens_zoom = zoom;
                            if let (Tool::Select, Some(mark)) = (this.tool, this.selected) {
                                let image = [this.source.width, this.source.height];
                                this.edits.set_lens_zoom(mark, zoom, image);
                            }
                            cx.notify();
                        }),
                    )
                }));
        }
        if let Some(current) = filled {
            row = row.child(separator(cx)).children(
                [
                    ("shape-outline", "Outline", "Outline only", false),
                    ("shape-filled", "Filled", "Filled shape", true),
                ]
                .map(|(id, label, description, filled)| {
                    choice(
                        cx,
                        id,
                        label,
                        description,
                        current == filled,
                        locked,
                        cx.listener(move |this, _, _, cx| {
                            this.shape_filled = filled;
                            if let (Tool::Select, Some(mark)) = (this.tool, this.selected) {
                                this.edits.set_filled(mark, filled);
                            }
                            cx.notify();
                        }),
                    )
                }),
            );
        }
        if let Some(current) = style {
            row = row.child(separator(cx)).children(LINE_STYLES.map(|(id, description, line)| {
                let middle = PICTURE.1 as f32 / 2.;
                let picture = MarkPath {
                    contours: vec![vec![[0., middle], [PICTURE.0 as f32, middle]]],
                    stroke: Some(2.),
                    closed: false,
                    dash: line.dash(2),
                };
                style_choice(
                    cx,
                    id,
                    description,
                    vec![picture],
                    current.line == line && filled != Some(true),
                    filled == Some(true) || locked,
                    cx.listener(move |this, _, _, cx| {
                        this.change_style(|style| style.line = line, cx)
                    }),
                )
            }));
            if arrow {
                row = row.child(separator(cx)).children(ARROW_KINDS.map(
                    |(id, description, kind)| {
                        style_choice(
                            cx,
                            id,
                            description,
                            arrow_picture(MarkStyle { arrow: kind, ..Default::default() }),
                            current.arrow == kind,
                            locked,
                            cx.listener(move |this, _, _, cx| {
                                this.change_style(|style| style.arrow = kind, cx)
                            }),
                        )
                    },
                ));
            }
            if frame {
                row = row.child(separator(cx)).children(RADII.map(
                    |(id, description, radius, shown)| {
                        style_choice(
                            cx,
                            id,
                            description,
                            frame_picture(MarkStyle { radius: shown, ..Default::default() }),
                            current.radius == radius,
                            locked,
                            cx.listener(move |this, _, _, cx| {
                                this.change_style(|style| style.radius = radius, cx)
                            }),
                        )
                    },
                ));
            }
            row = row.child(separator(cx)).child(choice(
                cx,
                "mark-shadow",
                "Shadow",
                "Shadow under the mark",
                current.shadow,
                locked,
                cx.listener(move |this, _, _, cx| {
                    this.change_style(|style| style.shadow = !current.shadow, cx)
                }),
            ));
        }
        if let Some(current) = opacity {
            row = row.child(separator(cx)).children(OPACITIES.map(
                |(id, label, description, opacity)| {
                    choice(
                        cx,
                        id,
                        label,
                        description,
                        current == opacity,
                        locked,
                        cx.listener(move |this, _, _, cx| {
                            if spotlight {
                                this.spotlight_opacity = opacity;
                            } else {
                                this.highlight_opacity = opacity;
                            }
                            if let (Tool::Select, Some(mark)) = (this.tool, this.selected) {
                                this.edits.set_highlight_opacity(mark, opacity);
                            }
                            cx.notify();
                        }),
                    )
                },
            ));
        }
        if self.tool == Tool::Sticker {
            let pointer = action(
                cx,
                "sticker-pointer",
                Glyph::MousePointer,
                "Mouse pointer",
                false,
                cx.listener(|this, _, _, cx| {
                    this.sticker = 0;
                    cx.notify();
                }),
            );
            row = row.child(chosen(cx, pointer, self.sticker == 0)).child(separator(cx)).children(
                stickers::EMOJI.iter().enumerate().map(|(index, emoji)| {
                    let button = Button::new(("sticker", index))
                        .ghost()
                        .small()
                        .label(*emoji)
                        .accessibility_label(*emoji)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.sticker = index + 1;
                            cx.notify();
                        }));
                    chosen(cx, button, self.sticker == index + 1)
                }),
            );
        }
        if text {
            let font = self.text_font.clone().unwrap_or_else(|| tr("Standard font"));
            row = row
                .child(separator(cx))
                .child(
                    Button::new("text-font")
                        .ghost()
                        .small()
                        .accessibility_label(tr(format!("Font: {font}")))
                        .tooltip(tr("Choose the font"))
                        .toggled(self.font_picker.is_some())
                        .disabled(self.text_loading)
                        .child(div().max_w(px(140.)).truncate().child(font))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_font_picker(window, cx)
                        })),
                )
                .child(separator(cx))
                .children(TEXT_SIZES.map(|(id, label, description, size)| {
                    choice(
                        cx,
                        id,
                        label,
                        description,
                        self.text_size == size,
                        self.text_loading,
                        cx.listener(move |this, _, _, cx| {
                            this.text_size = size;
                            cx.notify();
                        }),
                    )
                }))
                .child(action(
                    cx,
                    "text-smaller",
                    Glyph::Minus,
                    "Smaller text · Shift changes it by one pixel",
                    self.text_loading || self.text_size == *crate::caption::TEXT_SIZES.start(),
                    cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                        this.text_size =
                            text_size_step(this.text_size, false, event.modifiers().shift);
                        cx.notify();
                    }),
                ))
                .child(
                    div()
                        .min_w(px(44.))
                        .text_center()
                        .text_sm()
                        .child(format!("{} px", self.text_size)),
                )
                .child(action(
                    cx,
                    "text-larger",
                    Glyph::Plus,
                    "Larger text · Shift changes it by one pixel",
                    self.text_loading || self.text_size == *crate::caption::TEXT_SIZES.end(),
                    cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                        this.text_size =
                            text_size_step(this.text_size, true, event.modifiers().shift);
                        cx.notify();
                    }),
                ))
                .child(separator(cx))
                .child(chosen(
                    cx,
                    action(
                        cx,
                        "text-bold",
                        Glyph::Bold,
                        "Bold",
                        self.text_loading,
                        cx.listener(|this, _, _, cx| {
                            this.text_bold = !this.text_bold;
                            cx.notify();
                        }),
                    ),
                    self.text_bold,
                ))
                .child(chosen(
                    cx,
                    action(
                        cx,
                        "text-italic",
                        Glyph::Italic,
                        "Italic",
                        self.text_loading,
                        cx.listener(|this, _, _, cx| {
                            this.text_italic = !this.text_italic;
                            cx.notify();
                        }),
                    ),
                    self.text_italic,
                ));
        }
        if self.tool == Tool::Number {
            let next = self
                .edits
                .last_number
                .checked_add(1)
                .map_or_else(|| "Limit reached".into(), |next| {
                    format!("Next: {}", self.number_style.label(next))
                });
            row = row
                .child(separator(cx))
                .children(NUMBER_STYLES.map(|(id, label, description, style)| {
                    choice(
                        cx,
                        id,
                        label,
                        description,
                        self.number_style == style,
                        locked,
                        cx.listener(move |this, _, _, cx| {
                            this.number_style = style;
                            cx.notify();
                        }),
                    )
                }))
                .child(div().px_1().text_sm().child(tr(next)))
                .child(action(
                    cx,
                    "restart-numbers",
                    Glyph::ListRestart,
                    "Restart at 1",
                    self.edits.last_number == 0 || self.text_loading || self.text_draft.is_some(),
                    cx.listener(|this, _, _, cx| {
                        this.edits.restart_numbers();
                        this.text_error = None;
                        cx.notify();
                    }),
                ));
        }
        if let Some(mark) = selected {
            let layer = |forward| self.edits.layer_target(mark, forward).is_none();
            let duplicate = self.edits.duplicate_target(mark).err();
            row = row
                .when(color.is_some(), |row| row.child(separator(cx)))
                .when(matches!(mark, Selected::Text(_)), |row| {
                    row.child(action(
                        cx,
                        "edit-text",
                        Glyph::TextCursorInput,
                        "Edit text",
                        self.text_draft.is_some() || self.text_loading,
                        cx.listener(|this, _, window, cx| {
                            if let Some(Selected::Text(index)) = this.selected
                                && let Some(text) = this.edits.texts.get(index)
                            {
                                let at = [text.area.x, text.area.y];
                                this.begin_text(at, Some(index), None, window, cx);
                            }
                        }),
                    ))
                })
                .child(action(
                    cx,
                    "duplicate-annotation",
                    Glyph::CopyPlus,
                    duplicate.unwrap_or("Duplicate (Ctrl+D)"),
                    locked || duplicate.is_some(),
                    cx.listener(|this, _, _, cx| this.duplicate_selection(cx)),
                ))
                .child(action(
                    cx,
                    "layer-forward",
                    Glyph::BringToFront,
                    "Bring forward",
                    locked || layer(true),
                    cx.listener(|this, _, _, cx| this.move_layer(true, cx)),
                ))
                .child(action(
                    cx,
                    "layer-backward",
                    Glyph::SendToBack,
                    "Send backward",
                    locked || layer(false),
                    cx.listener(|this, _, _, cx| this.move_layer(false, cx)),
                ))
                .child(action(
                    cx,
                    "delete-annotation",
                    Glyph::Trash,
                    "Delete (Del)",
                    false,
                    cx.listener(|this, _, _, cx| this.delete_selection(cx)),
                ));
        }
        let bare = color.is_none() && selected.is_none();
        if bare {
            row = row.child(
                div()
                    .px_1()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .text_sm()
                    .text_color(rgb(theme.muted))
                    .child(tr(self.hint())),
            );
        }
        if self.tool == Tool::Crop {
            row = row
                .when(self.edits.crop.is_some(), |row| {
                    row.child(separator(cx)).child(capture_button(
                        cx,
                        "crop-full-image",
                        if self.in_overlay() { "Select again" } else { "Full image" },
                        self.drag.is_some(),
                        cx.listener(|this, _, _, cx| {
                            this.edits.set_crop(None);
                            this.drag = None;
                            cx.notify();
                        }),
                    ))
                })
                .when(self.in_overlay(), |row| {
                    self.orientation_buttons(cx)
                        .into_iter()
                        .chain(self.zoom_buttons(view, cx))
                        .fold(row.child(separator(cx)), |row, button| row.child(button))
                });
        }
        row
    }

    /// Changes the selected mark, and every mark drawn from now on.
    fn change_style(&mut self, change: impl Fn(&mut MarkStyle), cx: &mut Context<Self>) {
        change(&mut self.mark_style);
        if let (Tool::Select, Some(mark)) = (self.tool, self.selected)
            && let Some(mut style) = self.edits.style(mark)
        {
            change(&mut style);
            self.edits.set_style(mark, style);
        }
        cx.notify();
    }

    pub(super) fn use_color(
        &mut self,
        color: u32,
        spotlight: bool,
        same_change: bool,
        cx: &mut Context<Self>,
    ) {
        if spotlight {
            self.spotlight_color = color;
        } else {
            self.frame_color = color;
        }
        if let (Tool::Select, Some(mark)) = (self.tool, self.selected) {
            self.edits.set_color(mark, color, same_change);
        }
        self.drag = None;
        cx.notify();
    }

    fn toggle_color_picker(
        &mut self,
        current: u32,
        spotlight: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::workspace::{ColorPicked, ColorPicker};
        self.font_picker = None;
        if self.color_picker.take().is_some() {
            window.focus(&self.focus, cx);
        } else {
            let picker = cx.new(|cx| ColorPicker::new(current, tr("Own color"), cx));
            let picked = cx.subscribe(&picker, move |this, _, picked: &ColorPicked, cx| {
                this.use_color(picked.color, spotlight, picked.same_change, cx)
            });
            self.color_picker = Some((picker, picked));
        }
        cx.notify();
    }

    fn orientation_buttons(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let blocked = !self.base_transform_available();
        let label = |name: &str| {
            if blocked {
                format!("{name} (before cropping or marking)")
            } else {
                name.to_string()
            }
        };
        vec![
            action(
                cx,
                "rotate-image",
                Glyph::RotateCw,
                label("Rotate"),
                blocked,
                cx.listener(|this, _, window, cx| {
                    this.transform_base(this.edits.orientation.rotate(), window, cx)
                }),
            ),
            action(
                cx,
                "flip-image-horizontal",
                Glyph::FlipHorizontal2,
                label("Flip horizontally"),
                blocked,
                cx.listener(|this, _, window, cx| {
                    this.transform_base(this.edits.orientation.flip(false), window, cx)
                }),
            ),
            action(
                cx,
                "flip-image-vertical",
                Glyph::FlipVertical2,
                label("Flip vertically"),
                blocked,
                cx.listener(|this, _, window, cx| {
                    this.transform_base(this.edits.orientation.flip(true), window, cx)
                }),
            ),
        ]
    }

    fn zoom_buttons(&self, view: ViewState, cx: &mut Context<Self>) -> Vec<Button> {
        let ViewState {
            scale,
            minimum,
            maximum,
            dpi,
            ..
        } = view;
        let step = |factor: f32| {
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                let next = (this.zoom.unwrap_or(scale) * factor).clamp(minimum, maximum);
                this.set_zoom(Some(next), scale, cx)
            })
        };
        vec![
            action(
                cx,
                "zoom-out",
                Glyph::ZoomOut,
                "Zoom out",
                scale <= minimum,
                step(1. / 1.25),
            ),
            Button::new("zoom-actual")
                .ghost()
                .small()
                .label(tr(format!("{:.0}%", scale * dpi * 100.)))
                .accessibility_label(tr("Show actual size"))
                .tooltip(tr("Actual size"))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.set_zoom(Some(1. / dpi), scale, cx)),
                ),
            action(
                cx,
                "zoom-in",
                Glyph::ZoomIn,
                "Zoom in",
                scale >= maximum,
                step(1.25),
            ),
            action(
                cx,
                "zoom-fit",
                Glyph::Maximize,
                "Fit to window",
                self.zoom.is_none(),
                cx.listener(move |this, _, _, cx| this.set_zoom(None, scale, cx)),
            ),
        ]
    }

    fn output_buttons(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let blocked = self.output_blocked();
        let label = |text: &str, mode: OutputMode| {
            let enter = if self.confirm_mode() == mode { " · Enter" } else { "" };
            format!("{text}{enter}")
        };
        let output = |mode: OutputMode| {
            cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.export(mode, cx))
        };
        vec![
            crate::ui_button(
                cx,
                "export-copy-only",
                "Copy",
                blocked,
                true,
                output(OutputMode::CopyOnly),
            )
            .with_size(crate::ui::Size::Small)
            .tooltip(tr(label("Copy without saving (Ctrl+C)", OutputMode::CopyOnly))),
            action(
                cx,
                "export-save-only",
                Glyph::Save,
                label("Save without copying (Ctrl+S)", OutputMode::SaveOnly),
                blocked,
                output(OutputMode::SaveOnly),
            )
            .label(tr("Save")),
            action(
                cx,
                "export-save-copy",
                Glyph::SaveAll,
                label("Save and copy", OutputMode::SaveAndCopy),
                blocked,
                output(OutputMode::SaveAndCopy),
            )
            .label(tr("Copy and save")),
            action(
                cx,
                "export-upload",
                Glyph::Upload,
                if self.upload_available {
                    "Upload"
                } else {
                    "Upload (set up a destination first)"
                },
                blocked || !self.upload_available,
                output(OutputMode::Upload),
            )
            .label(tr("Upload")),
        ]
    }

    /// Output actions beside the frozen selection.
    pub(super) fn render_direct_actions(&self, cx: &mut Context<Self>) -> gpui::Div {
        pill(cx).children(self.output_buttons(cx))
    }

    /// Standalone footer: orientation, size and zoom.
    pub(super) fn render_footer(&self, view: ViewState, cx: &mut Context<Self>) -> gpui::Div {
        let theme = crate::theme::current(cx);
        div()
            .h(px(FOOTER_HEIGHT))
            .px_2()
            .gap_2()
            .flex()
            .items_center()
            .bg(rgb(theme.sidebar))
            .border_t_1()
            .border_color(rgb(theme.border))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .children(self.orientation_buttons(cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_center()
                    .text_ellipsis()
                    .text_sm()
                    .text_color(rgb(theme.muted))
                    .child(tr(format!("{} × {}", view.size[0], view.size[1]))),
            )
            .child(div().flex().flex_none().items_center().children(self.zoom_buttons(view, cx)))
    }

    /// Text entry beside the clicked position.
    pub(super) fn render_text_entry(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let draft = self.text_draft.as_ref()?;
        Some(
            pill(cx)
                .flex_nowrap()
                .flex_col()
                .items_stretch()
                .gap_1()
                .w(px(TEXT_ENTRY_WIDTH))
                .child(draft.input.clone())
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_1()
                        .child(capture_button(
                            cx,
                            "cancel-text",
                            "Cancel",
                            false,
                            cx.listener(|this, _, window, cx| this.cancel_text(window, cx)),
                        ))
                        .child(crate::ui_button(
                            cx,
                            "apply-text",
                            "Apply",
                            self.text_loading || self.pixelation_loading || self.blur_loading,
                            true,
                            cx.listener(|this, _, window, cx| this.commit_text(window, cx)),
                        )),
                ),
        )
    }

    pub(super) fn reset_edits(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edits.reset();
        self.pen_trace.clear();
        self.pen_limit_hit = false;
        for asset in self.text_assets.drain(..) {
            window.drop_image(asset.preview.clone()).ok();
        }
        for asset in self.picture_assets.drain(..) {
            window.drop_image(asset.preview.clone()).ok();
        }
        self.selected = None;
        self.drag = None;
        self.sync_orientation(window, cx);
        cx.notify();
    }
}
