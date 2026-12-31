//! Native Win32 popup menus follow a dark app appearance.
//!
//! Tray and system `HMENU` popups stay classic-light unless the process opts in
//! through uxtheme `SetPreferredAppMode` (ordinal 135) and `FlushMenuThemes`
//! (ordinal 136). Those entry points are undocumented; missing them leaves the
//! stock light menu. Explorer jump lists still follow the system, not the app.
//! Palette-colored owner-draw stays out: macOS/Linux will use native dark menus
//! the same way.

use std::sync::OnceLock;
use windows_sys::{
    Win32::{
        Foundation::{HMODULE, HWND},
        System::{
            Diagnostics::Debug::MessageBeep,
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
        UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONHAND},
    },
    core::BOOL,
    w,
};

const FORCE_DARK: i32 = 2;
const FORCE_LIGHT: i32 = 3;

type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type FlushMenuThemes = unsafe extern "system" fn();

fn uxtheme() -> HMODULE {
    static MODULE: OnceLock<usize> = OnceLock::new();
    *MODULE.get_or_init(|| {
        let handle = unsafe {
            LoadLibraryExW(
                w!("uxtheme.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        handle as usize
    }) as HMODULE
}

/// Make native popup menus dark or light to match the current appearance.
///
/// Returns whether both uxtheme entry points resolved. Older Windows keeps the
/// classic light menu when they are missing.
pub fn apply_native_menus(dark: bool) -> bool {
    let module = uxtheme();
    if module.is_null() {
        return false;
    }
    let Some(set_mode) = (unsafe { GetProcAddress(module, 135usize as *const u8) }) else {
        return false;
    };
    let Some(flush) = (unsafe { GetProcAddress(module, 136usize as *const u8) }) else {
        return false;
    };
    let set_mode = unsafe {
        std::mem::transmute::<unsafe extern "system" fn() -> isize, SetPreferredAppMode>(set_mode)
    };
    let flush = unsafe {
        std::mem::transmute::<unsafe extern "system" fn() -> isize, FlushMenuThemes>(flush)
    };
    unsafe {
        set_mode(if dark { FORCE_DARK } else { FORCE_LIGHT });
        flush();
    }
    true
}

/// Lets a menu of this window follow the mode of the app. Windows offers this only by number.
///
/// # Safety
/// `window` must be a window handle; one that closed meanwhile only makes the call fail.
pub unsafe fn follow_app_mode(window: HWND) {
    const ALLOW_FOR_WINDOW: usize = 133;
    let module = uxtheme();
    if module.is_null() {
        return;
    }
    // SAFETY: the module stays loaded, and the number has named this function with this
    // signature since Windows 10 1903; a missing one is skipped.
    unsafe {
        if let Some(function) = GetProcAddress(module, ALLOW_FOR_WINDOW as *const u8) {
            let allow: unsafe extern "system" fn(HWND, BOOL) -> BOOL =
                std::mem::transmute(function);
            allow(window, 1);
        }
    }
}

type PlaySound = unsafe extern "system" fn(*const u16, HMODULE, u32) -> BOOL;

/// Loaded with the first sound only, so nobody else pays for it.
fn play_sound() -> Option<PlaySound> {
    static FUNCTION: OnceLock<Option<PlaySound>> = OnceLock::new();
    *FUNCTION.get_or_init(|| {
        // SAFETY: the module stays loaded, and the function has had this signature since Windows 95.
        unsafe {
            let module = LoadLibraryExW(
                w!("winmm.dll"),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            let function = GetProcAddress(module, c"PlaySoundW".as_ptr().cast())?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, PlaySound>(function))
        }
    })
}

fn sound_file(success: bool) -> std::path::PathBuf {
    let name = if success { "Windows Notify System Generic.wav" } else { "Windows Critical Stop.wav" };
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&windows).join("Media").join(name)
}

/// Plays a sound that comes with Windows, without waiting for its end. The file and not the event
/// of the sound scheme: with the scheme "No Sounds" Windows would stay silent. Reads the file, so
/// call it on a worker.
pub fn system_sound(success: bool) {
    use std::os::windows::ffi::OsStrExt;
    const ASYNC: u32 = 0x1;
    const NO_DEFAULT: u32 = 0x2;
    const FILE_NAME: u32 = 0x2_0000;
    let path: Vec<u16> = sound_file(success).as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the path ends with a zero and is only read during the call.
    let played = play_sound().is_some_and(|play| unsafe {
        play(path.as_ptr(), std::ptr::null_mut(), ASYNC | NO_DEFAULT | FILE_NAME) != 0
    });
    if !played {
        // SAFETY: no pointers are involved.
        unsafe { MessageBeep(if success { MB_ICONASTERISK } else { MB_ICONHAND }) };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sounds_come_with_windows() {
        assert!(super::play_sound().is_some());
        // Editions without media features may lack the files; the system beep replaces them.
        for success in [true, false] {
            let file = super::sound_file(success);
            assert!(file.is_file() || !file.parent().unwrap().is_dir(), "{}", file.display());
        }
    }

    #[test]
    fn dark_native_menus_resolve_on_current_windows() {
        assert!(
            super::apply_native_menus(true),
            "Windows 10 1903+ exposes SetPreferredAppMode and FlushMenuThemes"
        );
    }
}
