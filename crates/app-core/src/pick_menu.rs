//! A native menu at the mouse pointer that works without a window of the app.

use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicIsize, Ordering},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};
use windows_sys::w;

/// The owner of the open menu; zero while there is none.
static OPEN: AtomicIsize = AtomicIsize::new(0);

struct Owner(HWND);

impl Drop for Owner {
    fn drop(&mut self) {
        OPEN.store(0, Ordering::Release);
        // SAFETY: this thread created the window.
        unsafe { DestroyWindow(self.0) };
    }
}

/// Shows the entries and waits for a choice; `None` for an entry draws a line. Belongs on a
/// thread of its own, because it blocks until the menu closes.
pub fn pick_from_menu(entries: &[Option<String>], dark: bool) -> Option<usize> {
    let _pixels = crate::screen_area::PhysicalPixels::enter();
    crate::apply_native_menus(dark);
    // SAFETY: every string outlives its call; window and menu are destroyed on this thread.
    let chosen = unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("STATIC"),
            w!("Shotlet"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return None;
        }
        let owner = Owner(window);
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (index, entry) in entries.iter().enumerate() {
            match entry {
                None => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
                Some(label) => {
                    // A single & would only underline the next letter.
                    let label: Vec<u16> =
                        label.replace('&', "&&").encode_utf16().chain([0]).collect();
                    AppendMenuW(menu, MF_STRING, index + 1, label.as_ptr())
                }
            };
        }
        crate::native_appearance::follow_app_mode(owner.0);
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Without the foreground a click elsewhere would not close the menu.
        SetForegroundWindow(owner.0);
        OPEN.store(owner.0 as isize, Ordering::Release);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenuEx(menu, flags, point.x, point.y, owner.0, null());
        DestroyMenu(menu);
        chosen
    };
    usize::try_from(chosen)
        .ok()?
        .checked_sub(1)
        .filter(|index| *index < entries.len())
}

/// Closes an open menu without a choice, so it is not in the next screenshot. Returns whether
/// there was one.
pub fn close_pick_menu() -> bool {
    let window = OPEN.load(Ordering::Acquire);
    if window == 0 {
        return false;
    }
    let mut result = 0;
    // SAFETY: a window that closed meanwhile only makes the call fail. The thread of the menu
    // does nothing but wait for messages, so it answers at once.
    unsafe {
        SendMessageTimeoutW(
            window as HWND,
            WM_CANCELMODE,
            0,
            0,
            SMTO_ABORTIFHUNG,
            100,
            &mut result,
        );
    }
    true
}
