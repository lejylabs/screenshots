//! The copy from the Microsoft Store, which Windows runs from an MSIX package. The Store updates it.
use std::path::PathBuf;

/// Whether this program runs from an MSIX package.
pub fn from_store() -> bool {
    family().is_some()
}

/// The folder that Windows gives to this package and deletes with it. Windows would redirect new files
/// in the usual folders but not existing ones, and so split the library of a copy from the setup.
pub(crate) fn folder() -> Option<PathBuf> {
    let local = directories::BaseDirs::new()?.data_local_dir().to_owned();
    Some(local.join("Packages").join(family()?).join("LocalState"))
}

#[cfg(target_os = "windows")]
fn family() -> Option<&'static str> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentPackageFamilyName(length: *mut u32, name: *mut u16) -> i32;
    }
    static FAMILY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAMILY
        .get_or_init(|| {
            // Windows allows 64 characters and a NUL.
            let mut name = [0; 65];
            let mut length = name.len() as u32;
            // The buffer is writable for the stated length.
            let status = unsafe { GetCurrentPackageFamilyName(&mut length, name.as_mut_ptr()) };
            let name = name.get(..(length as usize).checked_sub(1)?)?;
            (status == 0).then(|| String::from_utf16(name).ok()).flatten()
        })
        .as_deref()
}

#[cfg(not(target_os = "windows"))]
fn family() -> Option<&'static str> {
    None
}

#[cfg(test)]
#[test]
fn a_program_outside_a_package_keeps_the_usual_folders() {
    assert!(!from_store());
    assert!(folder().is_none());
}
