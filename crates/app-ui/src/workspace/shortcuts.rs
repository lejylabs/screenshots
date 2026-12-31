//! Shortcut fields: click one, press the keys, done. Nothing listens unless a field is recording.
use super::*;
use gpui::{FocusHandle, Keystroke, Modifiers, Subscription};

struct Recording {
    task: usize,
    held: Modifiers,
    _subscriptions: [Subscription; 3],
}

/// Rows with a fixed task; extra shortcuts follow them.
const FIXED: usize = app_core::CaptureHotkeys::LABELS.len();

#[derive(Default)]
pub(crate) struct ShortcutFields {
    /// One per row, created when a row is first used.
    focus: Vec<FocusHandle>,
    recording: Option<Recording>,
    /// Row to explain, with the reason a key was refused or none for the result of saving.
    note: Option<(usize, Option<String>)>,
}

fn held_label(held: Modifiers) -> String {
    [
        (held.control, "Ctrl+"),
        (held.alt, "Alt+"),
        (held.shift, "Shift+"),
        (held.platform, "Super+"),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect()
}

/// The stored spelling of a pressed key, or none if it cannot be a global shortcut.
fn shortcut_from(pressed: &Keystroke, cx: &App) -> Option<String> {
    // Windows reports Ctrl+Shift+4 as Ctrl plus the character above the 4; undo that.
    let mapped = gpui::KeybindingKeystroke::new_with_mapper(
        pressed.clone(),
        false,
        cx.keyboard_mapper().as_ref(),
    );
    let (mut held, mut key) = (*mapped.modifiers(), mapped.key().to_ascii_uppercase());
    if key.len() == 1
        && let Some(digit) = ")!@#$%^&*(".find(&key)
    {
        held.shift = true;
        key = digit.to_string();
    }
    if matches!(key.as_str(), "PRINT" | "PRINTSCREEN" | "SYS_REQ") {
        key = "PrintScreen".into();
    }
    let function = key
        .strip_prefix('F')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number));
    let plain = key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric();
    (plain || function || key == "PrintScreen").then(|| held_label(held) + &key)
}

impl CaptureWorkspace {
    pub(crate) fn record_shortcut(
        &mut self,
        task: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        while self.shortcuts.focus.len() <= task {
            self.shortcuts.focus.push(cx.focus_handle());
        }
        let focus = self.shortcuts.focus[task].clone();
        window.focus(&focus, cx);
        let (owner, target) = (cx.entity().downgrade(), window.window_handle());
        // Before key bindings, so Ctrl+1 is recorded instead of switching pages.
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == target
                && owner
                    .update(cx, |this, cx| this.shortcut_key(&event.keystroke, cx))
                    .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
        let blur = cx.on_blur(&focus, window, move |this, _, cx| {
            if this.shortcuts.recording.as_ref().is_some_and(|open| open.task == task) {
                this.stop_recording(cx);
            }
        });
        // In the background a global shortcut must capture again.
        let active = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.stop_recording(cx);
            }
        });
        self.shortcuts.note = None;
        self.shortcuts.recording = Some(Recording {
            task,
            held: Modifiers::default(),
            _subscriptions: [keys, blur, active],
        });
        cx.notify();
    }

    /// Keys of a row: the six fixed shortcuts, then the extra ones.
    fn shortcut_keys(&self, task: usize) -> &str {
        self.hotkey_bindings
            .0
            .get(task)
            .or_else(|| Some(&self.preferences.shortcuts.get(task.checked_sub(FIXED)?)?.keys))
            .map_or("", String::as_str)
    }

    fn shortcut_label(&self, task: usize) -> &'static str {
        app_core::CaptureHotkeys::LABELS
            .get(task)
            .copied()
            .or_else(|| {
                let entry = self.preferences.shortcuts.get(task.checked_sub(FIXED)?)?;
                Some(entry.action.label())
            })
            .unwrap_or("this shortcut")
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.shortcuts.recording.take().is_some() {
            self.shortcuts.note = None;
            cx.notify();
        }
    }

    /// Returns whether the key belongs to the field.
    fn shortcut_key(&mut self, pressed: &Keystroke, cx: &mut Context<Self>) -> bool {
        let Some(task) = self.shortcuts.recording.as_ref().map(|open| open.task) else {
            return false;
        };
        let bare = !pressed.modifiers.control && !pressed.modifiers.alt && !pressed.modifiers.platform;
        match pressed.key.as_str() {
            // A modifier tapped on its own.
            "shift" | "control" | "alt" | "platform" | "function" => {}
            "tab" if bare => {
                self.stop_recording(cx);
                return false;
            }
            "escape" if bare => self.stop_recording(cx),
            "backspace" | "delete" if bare => self.assign_shortcut(task, String::new(), cx),
            _ => match shortcut_from(pressed, cx) {
                Some(shortcut) => self.assign_shortcut(task, shortcut, cx),
                None => {
                    self.shortcuts.note = Some((
                        task,
                        Some("Use a letter, digit, F1–F24 or Print Screen".into()),
                    ));
                    cx.notify();
                }
            },
        }
        true
    }

    /// Active global shortcuts never reach the window as keys, so they arrive here.
    /// Returns whether a field took it, in which case it must not capture.
    pub(crate) fn record_active_shortcut(
        &mut self,
        command: app_core::CaptureCommand,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(task) = self.shortcuts.recording.as_ref().map(|open| open.task) else {
            return false;
        };
        let shortcut = self.shortcut_keys(command.row()).to_owned();
        self.assign_shortcut(task, shortcut, cx);
        true
    }

    fn assign_shortcut(&mut self, task: usize, shortcut: String, cx: &mut Context<Self>) {
        if self.shortcut_keys(task) == shortcut {
            self.stop_recording(cx);
            return;
        }
        let mut bindings = self.hotkey_bindings.clone();
        let mut extra = self.preferences.shortcuts.clone();
        let rows = FIXED + extra.len();
        let refused = if let Some(other) = (0..rows)
            .find(|row| !shortcut.is_empty() && self.shortcut_keys(*row) == shortcut)
        {
            Some(format!(
                "{shortcut} already belongs to {}",
                self.shortcut_label(other)
            ))
        } else {
            if task < FIXED {
                bindings.0[task] = shortcut;
            } else if let Some(entry) = extra.get_mut(task - FIXED) {
                entry.keys = shortcut;
            }
            bindings
                .validated()
                .map(drop)
                .and_then(|()| app_core::CustomShortcut::validated(extra.clone()).map(drop))
                .err()
                .map(|error| format!("{error:#}"))
        };
        if refused.is_none() {
            self.shortcuts.recording = None;
            self.save_shortcuts(bindings, extra, cx);
        }
        self.shortcuts.note = Some((task, refused));
        cx.notify();
    }

    pub(super) fn render_shortcut_field(
        &self,
        task: usize,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let label = self.shortcut_label(task);
        let current = self.shortcut_keys(task);
        let recording = self
            .shortcuts
            .recording
            .as_ref()
            .filter(|open| open.task == task);
        let text: gpui::SharedString = match recording {
            Some(open) if open.held == Modifiers::default() => "Press keys…".into(),
            Some(open) => format!("{}…", held_label(open.held)).into(),
            None if current.is_empty() => "Off".into(),
            None => current.to_owned().into(),
        };
        div()
            .w(px(210.))
            .flex()
            .items_center()
            .gap_1()
            .on_modifiers_changed(cx.listener(
                move |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                    if let Some(open) = &mut this.shortcuts.recording {
                        open.held = event.modifiers;
                        cx.notify();
                    }
                },
            ))
            // Windows announces Print Screen only when it is released.
            .on_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                if event.keystroke.key == "printscreen" {
                    this.shortcut_key(&event.keystroke, cx);
                }
            }))
            .child(
                Button::new(("capture-hotkey", task))
                    .outline()
                    .small()
                    .flex_1()
                    .min_w_0()
                    .selected(recording.is_some())
                    .when_some(self.shortcuts.focus.get(task), |button, focus| {
                        button.track_focus(focus)
                    })
                    .accessibility_label(tr(format!("Shortcut for {label}: {text}")))
                    .label(tr(text))
                    // A disabled button loses focus tracking, and leaving it must end recording.
                    .disabled(disabled && recording.is_none())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.shortcuts.recording.as_ref().is_some_and(|open| open.task == task) {
                            this.stop_recording(cx);
                        } else {
                            this.record_shortcut(task, window, cx);
                        }
                    })),
            )
            .child(
                Button::new(("clear-hotkey", task))
                    .ghost()
                    .small()
                    .icon(crate::ui::IconName::Close)
                    .accessibility_label(tr(format!("Turn off the shortcut for {label}")))
                    .tooltip(tr("Turn this shortcut off"))
                    .disabled(disabled || current.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.assign_shortcut(task, String::new(), cx)
                    })),
            )
    }

    #[cfg(target_os = "windows")]
    fn change_extra_shortcuts(
        &mut self,
        change: impl FnOnce(&mut Vec<app_core::CustomShortcut>),
        cx: &mut Context<Self>,
    ) {
        self.stop_recording(cx);
        self.shortcuts.note = None;
        let mut extra = self.preferences.shortcuts.clone();
        change(&mut extra);
        if extra != self.preferences.shortcuts {
            self.save_shortcuts(self.hotkey_bindings.clone(), extra, cx);
        }
    }

    /// Which saved region the shortcut takes.
    #[cfg(target_os = "windows")]
    fn render_shortcut_preset(
        &self,
        index: usize,
        presets: &[String],
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if presets.is_empty() {
            return hint(cx, "Save a region under “Exact region and presets…” first.")
                .text_xs()
                .into_any_element();
        }
        let chosen = &self.preferences.shortcuts[index].preset;
        let known = presets.iter().position(|name| name == chosen);
        let mut labels: Vec<gpui::SharedString> =
            presets.iter().map(|name| name.clone().into()).collect();
        if known.is_none() {
            labels.push("Choose a saved region".into());
        }
        let names = presets.to_vec();
        choice_menu(
            cx,
            ("extra-shortcut-preset", index),
            "Saved region".into(),
            labels,
            known.unwrap_or(presets.len()),
            disabled,
            move |this, picked, cx| {
                if let Some(name) = names.get(picked).cloned() {
                    this.change_extra_shortcuts(|extra| extra[index].preset = name, cx)
                }
            },
        )
        .into_any_element()
    }

    /// Rows the user adds: any task, with its own output and upload choice.
    #[cfg(target_os = "windows")]
    pub(super) fn render_extra_shortcuts(
        &self,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        use app_core::{CustomShortcut, ShortcutAction};
        let actions: Vec<gpui::SharedString> = ShortcutAction::ALL
            .map(|action| action.label().into())
            .to_vec();
        let outputs: Vec<gpui::SharedString> = super::OUTPUT_CHOICES.map(Into::into).to_vec();
        let presets: Vec<String> =
            self.region_presets.iter().map(|preset| preset.name.clone()).collect();
        let rows: Vec<_> = self
            .preferences
            .shortcuts
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let task = FIXED + index;
                let label = entry.action.label();
                let with_output = entry.action.takes_output();
                let first = presets.first().cloned();
                div()
                    .id(("extra-shortcut", index))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w(px(150.)).child(choice_menu(
                        cx,
                        ("extra-shortcut-action", index),
                        "What this shortcut does".into(),
                        actions.clone(),
                        ShortcutAction::ALL
                            .iter()
                            .position(|action| *action == entry.action)
                            .unwrap_or(0),
                        disabled,
                        move |this, picked, cx| {
                            this.change_extra_shortcuts(
                                |extra| {
                                    let action = ShortcutAction::ALL[picked];
                                    extra[index].action = action;
                                    extra[index].preset = first
                                        .clone()
                                        .filter(|_| action == ShortcutAction::Preset)
                                        .unwrap_or_default();
                                    if !action.takes_output() {
                                        extra[index].output = None;
                                        extra[index].upload = false;
                                    }
                                },
                                cx,
                            )
                        },
                    )))
                    .child(self.render_shortcut_field(task, disabled, cx))
                    .child(div().w(px(super::settings::OUTPUT_COLUMN)).when(with_output, |cell| {
                        cell.child(choice_menu(
                            cx,
                            ("extra-shortcut-output", index),
                            format!("After {label}"),
                            outputs.clone(),
                            super::output_choice(entry.output),
                            disabled,
                            move |this, picked, cx| {
                                this.change_extra_shortcuts(
                                    |extra| {
                                        extra[index].output = picked
                                            .checked_sub(1)
                                            .map(|index| CaptureOutputProfile::ALL[index]);
                                    },
                                    cx,
                                )
                            },
                        ))
                    }))
                    // Together with the button after it as wide as the last column.
                    .child(div().w(px(super::settings::LAST_COLUMN - 32.)).when(with_output, |cell| {
                        cell.child(
                            crate::ui::Checkbox::new(("extra-shortcut-upload", index))
                                .label(tr("Upload"))
                                .checked(entry.upload)
                                .disabled(disabled)
                                .on_change(cx.listener(move |this, on: &bool, _, cx| {
                                    let on = *on;
                                    this.change_extra_shortcuts(|extra| extra[index].upload = on, cx)
                                })),
                        )
                    }))
                    .child(
                        Button::new(("remove-extra-shortcut", index))
                            .ghost()
                            .small()
                            .icon(crate::ui::IconName::Delete)
                            .accessibility_label(tr(format!("Remove the extra shortcut for {label}")))
                            .tooltip(tr("Remove"))
                            .disabled(disabled)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.change_extra_shortcuts(
                                    |extra| {
                                        extra.remove(index);
                                    },
                                    cx,
                                )
                            })),
                    )
                    .when(entry.action == ShortcutAction::Preset, |row| {
                        row.child(
                            div()
                                .w_full()
                                .child(self.render_shortcut_preset(index, &presets, disabled, cx)),
                        )
                    })
                    .children(self.shortcut_note(task).map(|note| {
                        div().w_full().child(hint(cx, note).text_xs())
                    }))
            })
            .collect();
        let full = rows.len() >= CustomShortcut::MAX;
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(rows)
            .child(div().flex().child(capture_button(
                cx,
                "add-extra-shortcut",
                "Add shortcut",
                disabled || full,
                cx.listener(|this, _, _, cx| {
                    this.change_extra_shortcuts(
                        |extra| {
                            extra.push(CustomShortcut {
                                keys: String::new(),
                                action: ShortcutAction::Region,
                                output: None,
                                upload: false,
                                preset: String::new(),
                            })
                        },
                        cx,
                    )
                }),
            )))
    }

    /// Line below a row: what to do while recording, then what came of it.
    pub(super) fn shortcut_note(&self, task: usize) -> Option<gpui::SharedString> {
        match &self.shortcuts.note {
            Some((row, Some(reason))) if *row == task => Some(reason.clone().into()),
            Some((row, None)) if *row == task => Some(self.settings_status.clone().into()),
            _ => self
                .shortcuts
                .recording
                .as_ref()
                .filter(|open| open.task == task)
                .map(|_| {
                    "Escape cancels, Backspace turns it off. If nothing happens, the system or another app already uses these keys.".into()
                }),
        }
    }

    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn shortcut_test_state(&self) -> (Option<usize>, Option<(usize, Option<String>)>) {
        (
            self.shortcuts.recording.as_ref().map(|open| open.task),
            self.shortcuts.note.clone(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn pressed_keys_become_stored_shortcuts(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            for (pressed, stored) in [
                ("ctrl-shift-s", Some("Ctrl+Shift+S")),
                // How the platforms report Ctrl+Shift+4.
                ("ctrl-$", Some("Ctrl+Shift+4")),
                ("alt-7", Some("Alt+7")),
                ("f9", Some("F9")),
                ("ctrl-alt-f24", Some("Ctrl+Alt+F24")),
                ("f", Some("F")),
                ("shift-printscreen", Some("Shift+PrintScreen")),
                ("ctrl-space", None),
                ("ctrl-ö", None),
                ("left", None),
            ] {
                let key = Keystroke::parse(pressed).unwrap();
                assert_eq!(shortcut_from(&key, cx).as_deref(), stored, "{pressed}");
            }
        });
    }
}
