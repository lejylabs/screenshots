//! Drives a window in tests through real input events and reads what it shows.
//!
//! Shortened from GPUI Kit 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use gpui::{
    App, ElementId, InputEvent, KeyDownEvent, KeyUpEvent, Keystroke, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollEvent, Window,
};
use gpui_base::test_support::{self as observation, ElementSnapshot};

fn require(window: &Window, scope: &[ElementId], id: &ElementId) -> ElementSnapshot {
    observation::find(window, scope, id).unwrap_or_else(|| {
        panic!(
            "missing {id:?} in {scope:?}. Registered: {}",
            observation::registered_paths(window)
        )
    })
}

fn center(window: &Window, scope: &[ElementId], id: &ElementId) -> Point<Pixels> {
    let target = require(window, scope, id);
    assert!(target.visible(), "{id:?} is not visible at {:?}", target.path());
    target.bounds().center()
}

fn click_at(window: &mut Window, position: Point<Pixels>, cx: &mut App) {
    window.pointer_move(position, None, cx);
    window.pointer_down(position, MouseButton::Left, cx);
    window.pointer_up(position, MouseButton::Left, cx);
}

fn keystroke(key: &str, cx: &App) -> Keystroke {
    Keystroke::parse_with_os(key, cx.platform_info().os).expect("a valid test key")
}

/// Every step draws a frame, so the next one meets what the user would see.
pub(crate) trait TestWindowExt {
    fn render_frame(&mut self, cx: &mut App);
    fn find(&self, id: impl Into<ElementId>) -> ElementSnapshot;
    fn try_find(&self, id: impl Into<ElementId>) -> Option<ElementSnapshot>;
    /// Finds an element by its exact name for screen readers.
    fn find_by_label(&self, label: &str) -> ElementSnapshot;
    fn try_find_by_label(&self, label: &str) -> Option<ElementSnapshot>;
    /// Looks only inside one element.
    fn within(&mut self, id: impl Into<ElementId>) -> ScopedWindow<'_>;
    fn click(&mut self, id: impl Into<ElementId>, cx: &mut App);
    /// Clicks at a distance from the element's top left corner.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn click_at(&mut self, id: impl Into<ElementId>, offset: Point<Pixels>, cx: &mut App);
    fn scroll(&mut self, id: impl Into<ElementId>, delta: ScrollDelta, cx: &mut App);
    fn press(&mut self, key: &str, cx: &mut App);
    /// Types into what has the focus.
    fn input(&mut self, text: &str, cx: &mut App);
    fn pointer_move(
        &mut self,
        position: Point<Pixels>,
        pressed_button: Option<MouseButton>,
        cx: &mut App,
    );
    fn pointer_down(&mut self, position: Point<Pixels>, button: MouseButton, cx: &mut App);
    fn pointer_up(&mut self, position: Point<Pixels>, button: MouseButton, cx: &mut App);
    #[cfg(target_os = "windows")]
    fn key_up(&mut self, key: &str, cx: &mut App);
}

impl TestWindowExt for Window {
    fn render_frame(&mut self, cx: &mut App) {
        self.refresh();
        self.draw(cx).clear(cx);
    }

    fn find(&self, id: impl Into<ElementId>) -> ElementSnapshot {
        require(self, &[], &id.into())
    }

    fn try_find(&self, id: impl Into<ElementId>) -> Option<ElementSnapshot> {
        observation::find(self, &[], &id.into())
    }

    fn find_by_label(&self, label: &str) -> ElementSnapshot {
        self.try_find_by_label(label).unwrap_or_else(|| {
            panic!(
                "nothing is named {label:?}. Registered: {}",
                observation::registered_paths(self)
            )
        })
    }

    fn try_find_by_label(&self, label: &str) -> Option<ElementSnapshot> {
        let mut found: Vec<_> = observation::snapshots(self)
            .into_iter()
            .filter(|element| element.label() == Some(label))
            .collect();
        assert!(found.len() < 2, "{} elements are named {label:?}", found.len());
        found.pop()
    }

    fn within(&mut self, id: impl Into<ElementId>) -> ScopedWindow<'_> {
        let scope = observation::scope(self, &[], &id.into());
        ScopedWindow { window: self, scope }
    }

    fn click(&mut self, id: impl Into<ElementId>, cx: &mut App) {
        self.render_frame(cx);
        let position = center(self, &[], &id.into());
        click_at(self, position, cx);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn click_at(&mut self, id: impl Into<ElementId>, offset: Point<Pixels>, cx: &mut App) {
        self.render_frame(cx);
        let id = id.into();
        let target = require(self, &[], &id);
        assert!(target.visible(), "{id:?} is not visible at {:?}", target.path());
        let bounds = target.bounds();
        let position = bounds.origin + offset;
        assert!(bounds.contains(&position), "{offset:?} is outside of {id:?}: {bounds:?}");
        click_at(self, position, cx);
    }

    fn scroll(&mut self, id: impl Into<ElementId>, delta: ScrollDelta, cx: &mut App) {
        self.render_frame(cx);
        let position = center(self, &[], &id.into());
        self.pointer_move(position, None, cx);
        let event = ScrollEvent {
            position,
            delta,
            modifiers: self.modifiers(),
            ..Default::default()
        };
        self.dispatch_event(event.to_platform_input(), cx);
        self.render_frame(cx);
    }

    fn press(&mut self, key: &str, cx: &mut App) {
        let mut key = keystroke(key, cx);
        self.render_frame(cx);
        if matches!(key.key.as_str(), "enter" | "tab") {
            // As a real key these run their action and insert no text.
            let event = KeyDownEvent {
                keystroke: key.clone(),
                is_held: false,
                prefer_character_input: false,
            };
            self.dispatch_event(event.to_platform_input(), cx);
        } else {
            key = key.with_simulated_ime();
            self.dispatch_keystroke(key.clone(), cx);
        }
        // Buttons act when the key comes up.
        self.dispatch_event(KeyUpEvent { keystroke: key }.to_platform_input(), cx);
        self.render_frame(cx);
    }

    fn input(&mut self, text: &str, cx: &mut App) {
        self.render_frame(cx);
        for character in text.chars() {
            let character = character.to_string();
            let mut key = keystroke(&character, cx);
            key.key_char = Some(character);
            self.dispatch_keystroke(key, cx);
            self.render_frame(cx);
        }
    }

    fn pointer_move(
        &mut self,
        position: Point<Pixels>,
        pressed_button: Option<MouseButton>,
        cx: &mut App,
    ) {
        self.render_frame(cx);
        let modifiers = self.modifiers();
        let event = MouseMoveEvent { position, pressed_button, modifiers };
        self.dispatch_event(event.to_platform_input(), cx);
        self.render_frame(cx);
    }

    fn pointer_down(&mut self, position: Point<Pixels>, button: MouseButton, cx: &mut App) {
        self.render_frame(cx);
        let event = MouseDownEvent {
            button,
            position,
            modifiers: self.modifiers(),
            click_count: 1,
            first_mouse: false,
        };
        self.dispatch_event(event.to_platform_input(), cx);
        self.render_frame(cx);
    }

    fn pointer_up(&mut self, position: Point<Pixels>, button: MouseButton, cx: &mut App) {
        self.render_frame(cx);
        let event = MouseUpEvent {
            button,
            position,
            modifiers: self.modifiers(),
            click_count: 1,
        };
        self.dispatch_event(event.to_platform_input(), cx);
        self.render_frame(cx);
    }

    #[cfg(target_os = "windows")]
    fn key_up(&mut self, key: &str, cx: &mut App) {
        let mut keystroke = keystroke(key, cx);
        self.render_frame(cx);
        keystroke.modifiers |= self.modifiers();
        self.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
        self.render_frame(cx);
    }
}

pub(crate) struct ScopedWindow<'a> {
    window: &'a mut Window,
    scope: Vec<ElementId>,
}

impl ScopedWindow<'_> {
    pub fn click(&mut self, id: impl Into<ElementId>, cx: &mut App) {
        self.window.render_frame(cx);
        let position = center(self.window, &self.scope, &id.into());
        click_at(self.window, position, cx);
    }
}
