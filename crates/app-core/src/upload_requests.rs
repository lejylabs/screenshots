//! Files that the Explorer menu wants to have uploaded. Windows starts one process per file; each
//! leaves a small note here, and the running app takes them together.
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

const MAX_REQUESTS: usize = 100;
/// An upload that nobody took would come as a surprise later.
const EXPIRES: Duration = Duration::from_secs(10 * 60);
const MAX_PATH_BYTES: u64 = 128 * 1024;

fn folder() -> Result<PathBuf> {
    Ok(crate::app_folder(directories::ProjectDirs::data_local_dir)
        .context("No folder for upload requests")?
        .join("upload-requests"))
}

pub fn request_upload(path: &Path) -> Result<()> {
    request_in(&folder()?, path)
}

/// The requested files and folders, oldest first. Each is handed out once.
pub fn take_upload_requests() -> Result<Vec<PathBuf>> {
    take_from(&folder()?)
}

fn request_in(folder: &Path, path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "The path to upload must be absolute");
    let text = path.to_str().context("This file name cannot be uploaded")?;
    std::fs::create_dir_all(folder)?;
    let note = folder.join(uuid::Uuid::now_v7().to_string());
    // A note without its ending is still being written.
    std::fs::write(&note, text)?;
    std::fs::rename(&note, note.with_extension("request")).context("Could not request the upload")
}

fn take_from(folder: &Path) -> Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries?,
    };
    // The names begin with the time.
    let mut notes: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "request"))
        .collect();
    notes.sort();
    let mut paths = Vec::new();
    for note in notes {
        let fresh = note.metadata().is_ok_and(|data| {
            data.len() <= MAX_PATH_BYTES
                && data.modified().is_ok_and(|at| {
                    SystemTime::now().duration_since(at).is_ok_and(|age| age < EXPIRES)
                })
        });
        let text = std::fs::read_to_string(&note).ok().filter(|_| fresh);
        // Only what is gone from here cannot be uploaded twice.
        if std::fs::remove_file(&note).is_ok()
            && let Some(text) = text
            && paths.len() < MAX_REQUESTS
        {
            paths.push(text.into());
        }
    }
    Ok(paths)
}

#[cfg(test)]
#[test]
fn requests_are_taken_once_in_order_and_expire() {
    let root = std::env::temp_dir().join(format!("shotlet-requests-{}", uuid::Uuid::new_v4()));
    assert!(take_from(&root).unwrap().is_empty());
    let paths = ["one ä.png", "two & three"].map(|name| root.join(name));
    for path in &paths {
        request_in(&root, path).unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(request_in(&root, Path::new("relative.png")).is_err());
    let old = root.join(format!("{}.request", uuid::Uuid::now_v7()));
    std::fs::write(&old, "C:/old.png").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(SystemTime::now() - EXPIRES * 2)
        .unwrap();
    assert_eq!(take_from(&root).unwrap(), paths);
    assert!(take_from(&root).unwrap().is_empty());
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    std::fs::remove_dir_all(root).unwrap();
}
