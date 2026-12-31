//! Settings of the steps after a screenshot.
use super::settings::row;
use super::*;
use crate::ui::InputState;
use app_core::CaptureClipboard;

/// Argument fields of the own programs, made with the settings page.
#[derive(Default)]
pub(crate) struct ProgramFields(Vec<(String, gpui::Entity<InputState>)>);

impl CaptureWorkspace {
    /// Keeps one field per program while the settings are open.
    pub(super) fn prepare_program_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != ControlPage::Settings {
            self.program_fields.0.clear();
            return;
        }
        let programs = &self.preferences.after_capture.programs;
        let fields = &self.program_fields.0;
        if fields.len() == programs.len()
            && fields
                .iter()
                .zip(programs)
                .all(|((path, _), program)| *path == program.path)
        {
            return;
        }
        let programs = programs.clone();
        self.program_fields.0 = programs
            .into_iter()
            .map(|program| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(program.arguments)
                        .placeholder("{file}")
                        .validate(|value, _| {
                            value.len() <= 1024 && !value.chars().any(char::is_control)
                        })
                });
                // The save button appears with the first change.
                cx.subscribe(&input, |_, _, event: &crate::ui::InputEvent, cx| {
                    if matches!(event, crate::ui::InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                (program.path, input)
            })
            .collect();
    }

    pub(super) fn render_capture_clipboard(&self, cx: &mut Context<Self>) -> gpui::Div {
        let choices = CaptureClipboard::ALL;
        let current = self.preferences.after_capture.clipboard;
        row(
            cx,
            "In the clipboard",
            "What is copied in the end. Files and paths need a saved screenshot.",
        )
        .child(choice_menu(
            cx,
            ("capture-clipboard", 0),
            "In the clipboard".into(),
            choices.iter().map(|choice| choice.label().into()).collect(),
            choices
                .iter()
                .position(|choice| *choice == current)
                .unwrap_or(0),
            self.settings_loading || self.settings_saving,
            |this, index, cx| {
                if let Some(choice) = CaptureClipboard::ALL.get(index) {
                    this.change_preferences(
                        |preferences| preferences.after_capture.clipboard = *choice,
                        cx,
                    );
                }
            },
        ))
    }

    pub(super) fn render_capture_programs(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.settings_loading || self.settings_saving;
        let programs = &self.preferences.after_capture.programs;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                row(
                    cx,
                    "Own programs",
                    "Get the saved screenshot. {file} in the arguments stands for it, otherwise it comes last.",
                )
                .child(ui_button(
                    cx,
                    "add-capture-program",
                    "Add program…",
                    blocked || programs.len() >= app_core::CaptureProgram::MAX,
                    false,
                    cx.listener(|this, _, _, cx| this.add_capture_program(cx)),
                )),
            )
            .children(programs.iter().enumerate().map(|(index, program)| {
                let name = program.name();
                let input = self
                    .program_fields
                    .0
                    .get(index)
                    .filter(|(path, _)| *path == program.path)
                    .map(|(_, input)| input.clone());
                let changed = input
                    .as_ref()
                    .is_some_and(|input| input.read(cx).value().trim() != program.arguments);
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w(px(120.)).text_sm().text_ellipsis().child(name.clone()),
                    )
                    .children(input.map(|input| {
                        div().w(px(200.)).child(
                            Input::new(&input)
                                .id(("capture-program-arguments", index))
                                .aria_label(tr(format!("Arguments for {name}")))
                                .disabled(blocked),
                        )
                    }))
                    .when(changed, |view| {
                        view.child(
                            Button::new(("save-capture-program", index))
                                .outline()
                                .small()
                                .label(tr("Save"))
                                .disabled(blocked)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.save_program_arguments(index, cx)
                                })),
                        )
                    })
                    .child(
                        crate::ui::Checkbox::new(("start-capture-program", index))
                            .label(tr("Start every time"))
                            .checked(program.automatic)
                            .disabled(blocked)
                            .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                let on = *on;
                                this.change_preferences(
                                    |preferences| {
                                        if let Some(program) =
                                            preferences.after_capture.programs.get_mut(index)
                                        {
                                            program.automatic = on;
                                        }
                                    },
                                    cx,
                                )
                            })),
                    )
                    .child(
                        Button::new(("remove-capture-program", index))
                            .ghost()
                            .small()
                            .icon(crate::ui::IconName::Delete)
                            .accessibility_label(tr(format!("Remove {name}")))
                            .tooltip(tr("Remove"))
                            .disabled(blocked)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_preferences(
                                    |preferences| {
                                        let programs = &mut preferences.after_capture.programs;
                                        if index < programs.len() {
                                            programs.remove(index);
                                        }
                                    },
                                    cx,
                                )
                            })),
                    )
            }))
    }

    fn save_program_arguments(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((path, input)) = self.program_fields.0.get(index) else {
            return;
        };
        let (path, arguments) = (path.clone(), input.read(cx).value().trim().to_owned());
        self.change_preferences(
            |preferences| {
                if let Some(program) = preferences
                    .after_capture
                    .programs
                    .get_mut(index)
                    .filter(|program| program.path == path)
                {
                    program.arguments = arguments;
                }
            },
            cx,
        );
    }
}
