use super::Entry;
use gpui::{Action, App, Pixels, Point, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::{HMODULE, HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        UI::WindowsAndMessaging::{
            AppendMenuW, CreatePopupMenu, DestroyMenu, MF_GRAYED, MF_SEPARATOR, MF_STRING,
            SetForegroundWindow, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_TOPALIGN,
            TrackPopupMenuEx,
        },
    },
    core::{BOOL, w},
};

pub(super) fn show(
    entries: Vec<Entry>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Ok(RawWindowHandle::Win32(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    else {
        return;
    };
    let hwnd = handle.hwnd.get();
    let scale = window.scale_factor();
    let pixel = |value: Pixels| (f32::from(value) * scale).round() as i32;
    let point = POINT { x: pixel(position.x), y: pixel(position.y) };
    let window = Window::window_handle(window);
    // The menu runs its own message loop. In a task GPUI is not borrowed meanwhile,
    // so the window keeps drawing.
    cx.spawn(async move |cx| {
        if let Some(action) = run(hwnd, &entries, point) {
            window.update(cx, |_, window, cx| window.dispatch_action(action, cx)).ok();
        }
    })
    .detach();
}

fn run(hwnd: isize, entries: &[Entry], mut point: POINT) -> Option<Box<dyn Action>> {
    let hwnd = hwnd as HWND;
    // SAFETY: Every string outlives the call it is passed to, the menu is destroyed
    // exactly once, and a window that closed meanwhile only makes the calls fail.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (ix, entry) in entries.iter().enumerate() {
            match entry {
                None => AppendMenuW(menu, MF_SEPARATOR, 0, null()),
                Some(item) => {
                    let label: Vec<u16> = item.label.encode_utf16().chain([0]).collect();
                    let state = if item.enabled { MF_STRING } else { MF_STRING | MF_GRAYED };
                    AppendMenuW(menu, state, ix + 1, label.as_ptr())
                }
            };
        }
        ClientToScreen(hwnd, &mut point);
        SetForegroundWindow(hwnd);
        use_dark_menus(hwnd);
        let flags = TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD | TPM_NONOTIFY;
        let chosen = TrackPopupMenuEx(menu, flags, point.x, point.y, hwnd, null());
        DestroyMenu(menu);
        chosen
    };
    let ix = usize::try_from(chosen).ok()?.checked_sub(1)?;
    entries.get(ix)?.as_ref().map(|item| item.action.boxed_clone())
}

/// All appearances of the app are dark. Windows offers this only by number.
unsafe fn use_dark_menus(hwnd: HWND) {
    const ALLOW_FOR_WINDOW: usize = 133;
    const SET_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    const FORCE_DARK: i32 = 2;
    // SAFETY: The module comes from the system folder and stays loaded; the numbers
    // have named these functions with these signatures since Windows 10 1903, and a
    // missing one is skipped.
    unsafe {
        let module: HMODULE =
            LoadLibraryExW(w!("uxtheme.dll"), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return;
        }
        let find = |number: usize| GetProcAddress(module, number as *const u8);
        if let Some(function) = find(ALLOW_FOR_WINDOW) {
            let allow: unsafe extern "system" fn(HWND, BOOL) -> BOOL =
                std::mem::transmute(function);
            allow(hwnd, 1);
        }
        if let Some(function) = find(SET_APP_MODE) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(function);
            set(FORCE_DARK);
        }
        if let Some(function) = find(FLUSH_MENU_THEMES) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(function);
            flush();
        }
    }
}
