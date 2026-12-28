//! A key combination, written the way the operating system does.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use super::{
    ActiveTheme as _,
    tokens::{space, text},
};
use gpui::{
    App, Half as _, InteractiveElement as _, IntoElement, Keystroke, OperatingSystem,
    ParentElement as _, RenderOnce, Styled as _, Window, div, relative, rems,
};
use gpui_base::TestTextExt as _;

#[derive(IntoElement)]
pub struct Kbd(Keystroke);

impl Kbd {
    pub fn new(stroke: Keystroke) -> Self {
        Self(stroke)
    }

    fn text(&self, os: OperatingSystem) -> String {
        let apple = matches!(os, OperatingSystem::Mac | OperatingSystem::Ios);
        let pick = |symbol: &'static str, word: &'static str| if apple { symbol } else { word };
        let keys = &self.0;
        let mut parts: Vec<String> = [
            (keys.modifiers.function, pick("fn", "Fn")),
            (keys.modifiers.control, pick("⌃", "Ctrl")),
            (keys.modifiers.alt, pick("⌥", "Alt")),
            (keys.modifiers.shift, pick("⇧", "Shift")),
            (keys.modifiers.platform, pick("⌘", "Win")),
        ]
        .into_iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| name.to_owned())
        .collect();
        parts.push(match keys.key.as_str() {
            "ctrl" => pick("⌃", "Ctrl").into(),
            "alt" => pick("⌥", "Alt").into(),
            "shift" => pick("⇧", "Shift").into(),
            "cmd" => pick("⌘", "Win").into(),
            "backspace" => pick("⌫", "Backspace").into(),
            "delete" => pick("⌫", "Delete").into(),
            "escape" => pick("⎋", "Esc").into(),
            "enter" => pick("⏎", "Enter").into(),
            "pagedown" => "Page Down".into(),
            "pageup" => "Page Up".into(),
            "left" => pick("←", "Left").into(),
            "right" => pick("→", "Right").into(),
            "up" => pick("↑", "Up").into(),
            "down" => pick("↓", "Down").into(),
            key => {
                let mut letters = key.chars();
                letters
                    .next()
                    .map(|first| first.to_uppercase().chain(letters).collect())
                    .unwrap_or_default()
            }
        });
        parts.join(if apple { "" } else { "+" })
    }
}

impl RenderOnce for Kbd {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let os = cx.platform_info().os;
        let label = self.text(os);
        let theme = cx.theme();
        div()
            .debug_selector(|| format!("kbd:{}", self.0.unparse(os)))
            .text_color(theme.muted_foreground)
            .bg(theme.muted)
            .py(space::HALF)
            .px(space::X1)
            .min_w(rems(1.25))
            .text_center()
            .rounded(theme.radius.half())
            .line_height(relative(1.))
            .text_size(text::XS)
            .whitespace_normal()
            .flex_shrink_0()
            .child(label.clone())
            .test_text(label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_like_the_system_writes_them() {
        for (keys, windows, mac) in [
            ("ctrl-k", "Ctrl+K", "⌃K"),
            ("ctrl-alt-shift-f5", "Ctrl+Alt+Shift+F5", "⌃⌥⇧F5"),
            ("shift-escape", "Shift+Esc", "⇧⎋"),
            ("pagedown", "Page Down", "Page Down"),
        ] {
            let kbd = Kbd::new(Keystroke::parse(keys).unwrap());
            assert_eq!(kbd.text(OperatingSystem::Windows), windows);
            assert_eq!(kbd.text(OperatingSystem::Mac), mac);
        }
    }
}
