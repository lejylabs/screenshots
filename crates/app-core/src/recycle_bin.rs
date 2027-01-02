//! Moves files into the Windows Recycle Bin. Call on a worker.

use anyhow::{Context, Result, ensure};
use std::{os::windows::ffi::OsStrExt, path::Path};
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
    SHFILEOPSTRUCTW, SHFileOperationW,
};

/// Windows asks by itself before it deletes for good, such as on a drive without a Recycle Bin.
pub fn move_to_recycle_bin(path: &Path) -> Result<()> {
    let found = std::fs::symlink_metadata(path).context("The file is not there anymore")?;
    ensure!(found.is_file() && path.is_absolute(), "Only files can be moved to the Recycle Bin");
    let text = path.to_str().context("Invalid file path")?;
    // This function does not know the long form of a path.
    let text = match text.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(text).to_owned(),
    };
    // Two zeros end the list of files.
    let from: Vec<u16> = std::ffi::OsStr::new(&text).encode_wide().chain([0, 0]).collect();
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_NOERRORUI
            | FOF_SILENT
            | FOF_WANTNUKEWARNING) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: every pointer is null or refers to `from`, which ends with two zeros and outlives
    // the call.
    let code = unsafe { SHFileOperationW(&mut operation) };
    ensure!(
        code == 0 && operation.fAnyOperationsAborted == 0 && !path.exists(),
        "Windows did not move the file to the Recycle Bin (code {code})"
    );
    Ok(())
}
