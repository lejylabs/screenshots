//! Tells when a program of the user fills a whole display. Windows reports the changes; nothing
//! is asked repeatedly. Only the size of the window in front is followed.
use crate::{desktop_events, screen_area::PhysicalPixels};
use anyhow::{Result, ensure};
use std::{cell::Cell, marker::PhantomData, ptr::null_mut, rc::Rc};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromWindow},
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent},
        WindowsAndMessaging::{
            EVENT_OBJECT_LOCATIONCHANGE, EVENT_SYSTEM_FOREGROUND, GWL_STYLE, GetClassNameW,
            GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowThreadProcessId,
            IsIconic, IsWindowVisible, IsZoomed, OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WS_CAPTION,
        },
    },
};

#[derive(Clone, Copy)]
struct Watched {
    /// Follows the size of the window in front.
    size: HWINEVENTHOOK,
    process: u32,
    fullscreen: bool,
}

const NOTHING: Watched = Watched { size: null_mut(), process: 0, fullscreen: false };

thread_local! {
    // The events carry no data of their own and arrive on the thread that asked for them.
    static WATCHED: Cell<Watched> = const { Cell::new(NOTHING) };
}

/// Sends `DesktopEvent::Fullscreen` with each change while it exists. One at a time, on a thread
/// with a message loop.
pub struct FullscreenWatch {
    foreground: HWINEVENTHOOK,
    _same_thread: PhantomData<Rc<()>>,
}

impl FullscreenWatch {
    pub fn start() -> Result<Self> {
        let foreground = hook(EVENT_SYSTEM_FOREGROUND, 0);
        ensure!(
            !foreground.is_null(),
            "Windows does not report the program in front: {}",
            std::io::Error::last_os_error()
        );
        follow(unsafe { GetForegroundWindow() });
        Ok(Self { foreground, _same_thread: PhantomData })
    }
}

impl Drop for FullscreenWatch {
    fn drop(&mut self) {
        let watched = WATCHED.replace(NOTHING);
        // SAFETY: both hooks belong to this thread and are not used afterwards.
        unsafe {
            UnhookWinEvent(self.foreground);
            if !watched.size.is_null() {
                UnhookWinEvent(watched.size);
            }
        }
    }
}

fn hook(event: u32, process: u32) -> HWINEVENTHOOK {
    // SAFETY: the callback has the required form and lives as long as the program.
    unsafe {
        SetWinEventHook(event, event, null_mut(), Some(changed), process, 0, WINEVENT_OUTOFCONTEXT)
    }
}

unsafe extern "system" fn changed(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    // Text cursors and the like also report where they are.
    if object != OBJID_WINDOW || child != 0 || window.is_null() {
        return;
    }
    let front = unsafe { GetForegroundWindow() };
    if event == EVENT_SYSTEM_FOREGROUND {
        follow(front);
    } else if window == front {
        report(front);
    }
}

fn follow(front: HWND) {
    let mut watched = WATCHED.get();
    let mut process = 0;
    // SAFETY: a window that is gone only leaves the process at zero.
    unsafe { GetWindowThreadProcessId(front, &mut process) };
    if process != watched.process {
        if !watched.size.is_null() {
            // SAFETY: made by this thread and replaced below.
            unsafe { UnhookWinEvent(watched.size) };
        }
        let other = process != 0 && process != std::process::id();
        watched.size =
            if other { hook(EVENT_OBJECT_LOCATIONCHANGE, process) } else { null_mut() };
        watched.process = process;
        WATCHED.set(watched);
    }
    report(front);
}

fn report(front: HWND) {
    let mut watched = WATCHED.get();
    let fullscreen = fills_display(front);
    if fullscreen != watched.fullscreen {
        watched.fullscreen = fullscreen;
        WATCHED.set(watched);
        desktop_events::deliver(desktop_events::DesktopEvent::Fullscreen(fullscreen));
    }
}

fn fills_display(window: HWND) -> bool {
    let _pixels = PhysicalPixels::enter();
    let mut process = 0;
    let mut class = [0; 64];
    let mut area = RECT::default();
    let mut display =
        MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: all pointers are valid for the calls; a window that is gone only makes them fail.
    unsafe {
        GetWindowThreadProcessId(window, &mut process);
        if window.is_null()
            || process == std::process::id()
            || IsWindowVisible(window) == 0
            || IsIconic(window) != 0
            || GetWindowRect(window, &mut area) == 0
        {
            return false;
        }
        let length = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32).max(0);
        if is_shell(&String::from_utf16_lossy(&class[..length as usize])) {
            return false;
        }
        // Behind a hidden taskbar an ordinary maximized window is as large as the display.
        let titled = GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION;
        if titled && IsZoomed(window) != 0 {
            return false;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONULL);
        GetMonitorInfoW(monitor, &mut display) != 0 && covers(area, display.rcMonitor)
    }
}

/// The desktop, the taskbar and the pictures of Alt+Tab.
fn is_shell(class: &str) -> bool {
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "MultitaskingViewFrame",
        "XamlExplorerHostIslandWindow",
        "ForegroundStaging",
        "Windows.UI.Core.CoreWindow",
    ]
    .contains(&class)
}

fn covers(window: RECT, display: RECT) -> bool {
    window.left <= display.left
        && window.top <= display.top
        && window.right >= display.right
        && window.bottom >= display.bottom
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_over_the_whole_display_counts() {
        let area = |left, top, right, bottom| RECT { left, top, right, bottom };
        let display = area(1920, 0, 3840, 1080);
        assert!(covers(display, display));
        assert!(covers(area(1919, -1, 3841, 1081), display));
        assert!(!covers(area(1920, 0, 3840, 1040), display), "the taskbar is visible");
        assert!(!covers(area(0, 0, 1920, 1080), display), "another display");
        assert!(is_shell("WorkerW") && !is_shell("Chrome_WidgetWin_1"));
        assert!(!fills_display(null_mut()));
    }

    #[test]
    fn a_watch_ends_completely_and_can_start_again() {
        for _ in 0..2 {
            let watch = FullscreenWatch::start().unwrap();
            drop(watch);
            let left = WATCHED.get();
            assert!(left.size.is_null() && left.process == 0 && !left.fullscreen);
        }
    }
}
