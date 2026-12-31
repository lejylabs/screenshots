//! Bounded native-event bridge; receiving does not require a Tokio runtime.
use std::sync::{
    Arc,
    Mutex, Once, OnceLock,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::mpsc;

pub enum DesktopEvent {
    Reopen,
    /// The Explorer menu has left files to upload.
    Uploads,
    /// Whether a program fills a whole display from now on.
    Fullscreen(bool),
    /// One left click on the tray icon; a second one can still make it a double-click.
    TrayClick,
    TrayDoubleClick,
    Hotkey(global_hotkey::GlobalHotKeyEvent),
    Menu(tray_icon::menu::MenuEvent),
}

pub fn request_reopen() {
    deliver(DesktopEvent::Reopen);
}

pub fn request_uploads() {
    deliver(DesktopEvent::Uploads);
}

static SENDER: OnceLock<Mutex<Option<mpsc::Sender<DesktopEvent>>>> = OnceLock::new();
static INSTALL: Once = Once::new();

pub(crate) fn deliver(event: DesktopEvent) {
    if let Some(sender) = SENDER
        .get()
        .and_then(|slot| slot.lock().ok())
        .and_then(|slot| slot.clone())
        && let Err(mpsc::error::TrySendError::Full(_)) = sender.try_send(event)
    {
        tracing::warn!("desktop event queue full; action ignored, retry when idle");
    }
}

pub fn desktop_events() -> mpsc::Receiver<DesktopEvent> {
    let (sender, receiver) = mpsc::channel(32);
    *SENDER.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(sender);
    INSTALL.call_once(|| {
        global_hotkey::GlobalHotKeyEvent::set_event_handler(Some(
            |event: global_hotkey::GlobalHotKeyEvent| {
                if event.state == global_hotkey::HotKeyState::Pressed {
                    deliver(DesktopEvent::Hotkey(event));
                }
            },
        ));
        tray_icon::menu::MenuEvent::set_event_handler(Some(Arc::new(|event| {
            deliver(DesktopEvent::Menu(event))
        })));
        tray_icon::TrayIconEvent::set_event_handler(Some(|event| {
            static DOUBLE: AtomicBool = AtomicBool::new(false);
            if let Some(event) = tray_click(&event, &DOUBLE) {
                deliver(event);
            }
        }));
    });
    receiver
}

/// How long after a click a second one still counts as a double-click, as set in Windows.
pub fn double_click_time() -> std::time::Duration {
    // Reads one user setting and has no preconditions.
    let milliseconds =
        unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() };
    std::time::Duration::from_millis(milliseconds.into())
}

/// Windows reports a double-click as down, up, double-click, up: `double` drops that last up.
/// Pointer movement and other buttons need no wakeup.
fn tray_click(event: &tray_icon::TrayIconEvent, double: &AtomicBool) -> Option<DesktopEvent> {
    use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
    match event {
        TrayIconEvent::Click {
            button: MouseButton::Left,
            button_state,
            ..
        } => {
            let ends_double = double.swap(false, Ordering::Relaxed);
            (*button_state == MouseButtonState::Up && !ends_double)
                .then_some(DesktopEvent::TrayClick)
        }
        TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } => {
            double.store(true, Ordering::Relaxed);
            Some(DesktopEvent::TrayDoubleClick)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_tray_icon_tells_one_left_click_from_two() {
        use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};
        let click = |button, button_state| TrayIconEvent::Click {
            id: "tray".into(),
            position: Default::default(),
            rect: Default::default(),
            button,
            button_state,
            activation_token: None,
        };
        let down = || click(MouseButton::Left, MouseButtonState::Down);
        let up = || click(MouseButton::Left, MouseButtonState::Up);
        let double = |button| TrayIconEvent::DoubleClick {
            id: "tray".into(),
            position: Default::default(),
            rect: Default::default(),
            button,
        };
        let state = AtomicBool::new(false);
        let seen = |events: &[TrayIconEvent]| {
            events
                .iter()
                .filter_map(|event| tray_click(event, &state))
                .map(|event| match event {
                    DesktopEvent::TrayClick => "click",
                    DesktopEvent::TrayDoubleClick => "open",
                    _ => "other",
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(seen(&[down(), up()]), ["click"]);
        assert_eq!(
            seen(&[down(), up(), double(MouseButton::Left), up()]),
            ["click", "open"]
        );
        assert_eq!(seen(&[down(), up()]), ["click"]);
        // A double-click released elsewhere does not swallow the next click.
        assert_eq!(
            seen(&[double(MouseButton::Left), down(), up()]),
            ["open", "click"]
        );
        assert!(
            seen(&[
                click(MouseButton::Right, MouseButtonState::Up),
                double(MouseButton::Right),
                TrayIconEvent::Move {
                    id: "tray".into(),
                    position: Default::default(),
                    rect: Default::default(),
                },
            ])
            .is_empty()
        );
    }
    #[test]
    fn bridge_delivers_and_stays_bounded() {
        let mut receiver = desktop_events();
        for id in 0..40 {
            deliver(DesktopEvent::Hotkey(global_hotkey::GlobalHotKeyEvent {
                id,
                state: global_hotkey::HotKeyState::Pressed,
            }));
        }
        for expected in 0..32 {
            assert!(
                matches!(receiver.try_recv(), Ok(DesktopEvent::Hotkey(event)) if event.id == expected)
            );
        }
        assert!(receiver.try_recv().is_err());
    }
}
