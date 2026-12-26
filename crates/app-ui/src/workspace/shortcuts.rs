//! Shortcut fields: click one, press the keys, done. Nothing listens unless a field is recording.
use super::*;
use gpui::{FocusHandle, Keystroke, Modifiers, Subscription};

struct Recording {
    task: usize,
    held: Modifiers,
    _subscriptions: [Subscription; 3],
}

#[derive(Default)]
pub(crate) struct ShortcutFields {
    focus: Option<[FocusHandle; 6]>,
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
        let focus = self
            .shortcuts
            .focus
            .get_or_insert_with(|| std::array::from_fn(|_| cx.focus_handle()))[task]
            .clone();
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
        let shortcut = self.hotkey_bindings.0[command as usize].clone();
        self.assign_shortcut(task, shortcut, cx);
        true
    }

    fn assign_shortcut(&mut self, task: usize, shortcut: String, cx: &mut Context<Self>) {
        let mut bindings = self.hotkey_bindings.clone();
        if bindings.0[task] == shortcut {
            self.stop_recording(cx);
            return;
        }
        let refused = if let Some(other) = bindings
            .0
            .iter()
            .position(|taken| !shortcut.is_empty() && *taken == shortcut)
        {
            Some(format!(
                "{shortcut} already belongs to {}",
                app_core::CaptureHotkeys::LABELS[other]
            ))
        } else {
            bindings.0[task] = shortcut;
            bindings.validated().err().map(|error| format!("{error:#}"))
        };
        if refused.is_none() {
            self.shortcuts.recording = None;
            self.save_hotkeys(bindings, cx);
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
        let label = app_core::CaptureHotkeys::LABELS[task];
        let current = &self.hotkey_bindings.0[task];
        let recording = self
            .shortcuts
            .recording
            .as_ref()
            .filter(|open| open.task == task);
        let text: gpui::SharedString = match recording {
            Some(open) if open.held == Modifiers::default() => "Press keys…".into(),
            Some(open) => format!("{}…", held_label(open.held)).into(),
            None if current.is_empty() => "Off".into(),
            None => current.clone().into(),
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
                    .when_some(self.shortcuts.focus.as_ref(), |button, focus| {
                        button.track_focus(&focus[task])
                    })
                    .accessibility_label(format!("Shortcut for {label}: {text}"))
                    .label(text)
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
                    .icon(gpui::component::IconName::Close)
                    .accessibility_label(format!("Turn off the shortcut for {label}"))
                    .tooltip("Turn this shortcut off")
                    .disabled(disabled || current.is_empty())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.assign_shortcut(task, String::new(), cx)
                    })),
            )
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
