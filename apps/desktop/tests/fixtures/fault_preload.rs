//! Linux `LD_PRELOAD` library that fails chosen file operations of a private test run.
//! The tests compile it with `rustc`; it is never linked into or packaged with the app.
use std::{
    ffi::{CStr, OsString, c_char, c_int, c_uint, c_void},
    io::{Error, Write},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    sync::Mutex,
};

const NEXT: *mut c_void = -1isize as *mut c_void;
const EIO: c_int = 5;
const ENOSPC: c_int = 28;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn __errno_location() -> *mut c_int;
}

/// The next definition of a function this library replaces.
macro_rules! next {
    ($name:literal, $kind:ty) => {{
        // SAFETY: the C library defines this symbol with exactly this signature.
        unsafe {
            let symbol = dlsym(NEXT, $name.as_ptr());
            assert!(!symbol.is_null());
            std::mem::transmute::<*mut c_void, $kind>(symbol)
        }
    }};
}

static WRITTEN: Mutex<usize> = Mutex::new(0);
static REMOVED_FROM: Mutex<Option<PathBuf>> = Mutex::new(None);

fn variable(name: &str) -> Option<OsString> {
    std::env::var_os(format!("SCREENSHOTS_FAULT_{name}"))
}
fn mode(expected: &str) -> bool {
    variable("MODE").is_some_and(|mode| mode == expected)
}
fn path(descriptor: c_int) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/self/fd/{descriptor}")).ok()
}
/// Text prefix, not a path prefix: it selects staging files inside one directory.
fn selected(descriptor: c_int) -> bool {
    let (Some(path), Some(prefix)) = (path(descriptor), variable("PREFIX")) else {
        return false;
    };
    path.as_os_str().as_bytes().starts_with(prefix.as_bytes())
}
fn event(message: &str) {
    let Some(log) = variable("LOG") else { return };
    if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(log, "{message}");
    }
}
fn fail<T: From<i8>>(message: &str, code: c_int) -> T {
    event(message);
    // SAFETY: errno is a valid thread-local location; it is set last.
    unsafe { *__errno_location() = code };
    T::from(-1)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn write(descriptor: c_int, data: *const c_void, mut length: usize) -> isize {
    let actual = next!(c"write", extern "C" fn(c_int, *const c_void, usize) -> isize);
    if !mode("enospc") || !selected(descriptor) {
        return actual(descriptor, data, length);
    }
    let mut written = WRITTEN.lock().unwrap();
    if *written >= 4096 {
        return fail("write rejected", ENOSPC);
    }
    length = length.min(4096 - *written);
    let result = actual(descriptor, data, length);
    *written += usize::try_from(result).unwrap_or(0);
    result
}

#[unsafe(no_mangle)]
extern "C" fn fsync(descriptor: c_int) -> c_int {
    let actual = next!(c"fsync", extern "C" fn(c_int) -> c_int);
    if mode("fsync") && selected(descriptor) {
        return fail("file sync rejected", EIO);
    }
    let parent = if mode("after-unlink") {
        REMOVED_FROM.lock().unwrap().clone()
    } else if mode("parent-sync") {
        variable("PARENT").map(PathBuf::from)
    } else {
        None
    };
    if parent.is_some() && path(descriptor) == parent {
        return fail("parent sync rejected", EIO);
    }
    actual(descriptor)
}

/// Runs the real unlink, then marks its directory so that the following sync fails.
#[unsafe(no_mangle)]
extern "C" fn unlinkat(directory: c_int, name: *const c_char, flags: c_int) -> c_int {
    let actual = next!(c"unlinkat", extern "C" fn(c_int, *const c_char, c_int) -> c_int);
    let result = actual(directory, name, flags);
    let error = Error::last_os_error();
    if result == 0 && flags == 0 && mode("after-unlink") {
        // SAFETY: the successful call proves that `name` is a valid C string.
        let name = unsafe { CStr::from_ptr(name) };
        if variable("PREFIX").is_some_and(|prefix| name.to_bytes().starts_with(prefix.as_bytes())) {
            *REMOVED_FROM.lock().unwrap() = path(directory);
            event("unlinked");
        }
    }
    // SAFETY: errno is a valid thread-local location.
    unsafe { *__errno_location() = error.raw_os_error().unwrap_or(0) };
    result
}

#[unsafe(no_mangle)]
extern "C" fn renameat2(
    from: c_int,
    source: *const c_char,
    to: c_int,
    target: *const c_char,
    flags: c_uint,
) -> c_int {
    type Rename = extern "C" fn(c_int, *const c_char, c_int, *const c_char, c_uint) -> c_int;
    let actual = next!(c"renameat2", Rename);
    if mode("stage-publish") {
        // SAFETY: callers pass a valid C string.
        let name = unsafe { CStr::from_ptr(source) };
        if name.to_bytes().starts_with(b".screenshots-transfer-") {
            return fail("stage publish rejected", EIO);
        }
    }
    actual(from, source, to, target, flags)
}
