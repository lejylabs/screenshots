//! Reports new pictures and videos in chosen folders. Windows wakes the one thread when something
//! changes; it only looks at the clock while a new file is still being written.

use std::{
    collections::HashMap,
    fs::OpenOptions,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use windows_sys::Win32::{
    Foundation::{CloseHandle, ERROR_IO_PENDING, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Storage::FileSystem::*,
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
    },
};

pub const MAX_WATCHED_FOLDERS: usize = 8;
/// A file counts as finished when nothing changed for this long and nobody writes to it.
const QUIET: Duration = Duration::from_millis(700);
const LONGEST_WRITE: Duration = Duration::from_secs(30 * 60);
/// Further new files at the same moment are left out, so a copied archive cannot flood the app.
const MOST_PENDING: usize = 200;

#[derive(Debug, PartialEq, Eq)]
pub enum FolderEvent {
    /// Finished files.
    New(Vec<PathBuf>),
    /// This folder is no longer watched.
    Failed(PathBuf, String),
    /// Windows or the app had to leave out some files.
    Missed,
}

struct Handle(HANDLE);
// SAFETY: event and folder handles may be used and closed from any thread.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn event() -> std::io::Result<Handle> {
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(Handle(handle))
}

/// Ends the watching thread when it is dropped.
pub struct FolderWatch(Arc<Handle>);

impl Drop for FolderWatch {
    fn drop(&mut self) {
        unsafe { SetEvent(self.0.0) };
    }
}

impl FolderWatch {
    pub fn start(
        mut folders: Vec<PathBuf>,
    ) -> std::io::Result<(Self, mpsc::Receiver<FolderEvent>)> {
        folders.truncate(MAX_WATCHED_FOLDERS);
        let stop = Arc::new(event()?);
        let (sender, receiver) = mpsc::channel(32);
        let stopped = stop.clone();
        std::thread::Builder::new()
            .name("folder-watch".into())
            .stack_size(256 * 1024)
            .spawn(move || watch(folders, &stopped, &sender))?;
        Ok((Self(stop), receiver))
    }
}

/// Windows writes into the buffer and the request until the folder is closed or canceled, so both
/// stay in one place on the heap.
struct Folder {
    path: PathBuf,
    handle: Handle,
    changed: Handle,
    request: Box<OVERLAPPED>,
    /// Aligned like the records in it.
    buffer: Box<[u32; 4096]>,
    waiting: bool,
}

impl Folder {
    fn open(path: PathBuf) -> std::io::Result<Self> {
        let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        let handle = Handle(handle);
        let mut folder = Self {
            path,
            handle,
            changed: event()?,
            request: Box::new(unsafe { std::mem::zeroed() }),
            buffer: Box::new([0; 4096]),
            waiting: false,
        };
        folder.listen()?;
        Ok(folder)
    }

    fn listen(&mut self) -> std::io::Result<()> {
        *self.request = unsafe { std::mem::zeroed() };
        self.request.hEvent = self.changed.0;
        let started = unsafe {
            ReadDirectoryChangesW(
                self.handle.0,
                self.buffer.as_mut_ptr().cast(),
                size_of_val(&*self.buffer) as u32,
                0,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE,
                std::ptr::null_mut(),
                &mut *self.request,
                None,
            )
        };
        if started == 0 && unsafe { GetLastError() } != ERROR_IO_PENDING {
            return Err(std::io::Error::last_os_error());
        }
        self.waiting = true;
        Ok(())
    }

    /// Names that appeared (true) or changed (false); none when there were too many to report.
    fn changes(&mut self) -> std::io::Result<Option<Vec<(PathBuf, bool)>>> {
        let mut filled = 0;
        self.waiting = false;
        if unsafe { GetOverlappedResult(self.handle.0, &*self.request, &mut filled, 0) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        let bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(self.buffer.as_ptr().cast(), size_of_val(&*self.buffer))
        };
        let names = (filled > 0).then(|| {
            records(&bytes[..filled as usize])
                .into_iter()
                .map(|(name, new)| (self.path.join(name), new))
                .collect()
        });
        self.listen()?;
        Ok(names)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if self.waiting {
            let mut filled = 0;
            unsafe {
                CancelIoEx(self.handle.0, &*self.request);
                // The buffer must not go away before Windows is done with it.
                GetOverlappedResult(self.handle.0, &*self.request, &mut filled, 1);
            }
        }
    }
}

fn records(mut bytes: &[u8]) -> Vec<(String, bool)> {
    let number = |bytes: &[u8], at: usize| {
        bytes.get(at..at + 4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    };
    let mut found = Vec::new();
    while let (Some(next), Some(action), Some(length)) =
        (number(bytes, 0), number(bytes, 4), number(bytes, 8))
    {
        if let Some(name) = bytes.get(12..12 + length as usize) {
            let name: Vec<u16> =
                name.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            let new = match action {
                FILE_ACTION_ADDED | FILE_ACTION_RENAMED_NEW_NAME => Some(true),
                FILE_ACTION_MODIFIED => Some(false),
                _ => None,
            };
            if let (Some(new), Ok(name)) = (new, String::from_utf16(&name)) {
                found.push((name, new));
            }
        }
        match bytes.get(next as usize..) {
            Some(rest) if next > 0 => bytes = rest,
            _ => break,
        }
    }
    found
}

fn wanted(path: &Path) -> bool {
    path.extension().and_then(|kind| kind.to_str()).is_some_and(|kind| {
        ["png", "jpg", "jpeg", "webp", "gif", "mp4"]
            .iter()
            .any(|known| kind.eq_ignore_ascii_case(known))
    })
}

/// Whether the file has content and nobody is writing to it any more. `None`: it is gone.
fn finished(path: &Path) -> Option<bool> {
    match OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path) {
        Ok(file) => file.metadata().ok().map(|data| data.is_file() && data.len() > 0),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(false),
    }
}

fn watch(paths: Vec<PathBuf>, stop: &Handle, sender: &mpsc::Sender<FolderEvent>) {
    let mut folders = Vec::new();
    for path in paths {
        match Folder::open(path.clone()) {
            Ok(folder) => folders.push(folder),
            Err(error) => {
                let _ = sender.try_send(FolderEvent::Failed(path, error.to_string()));
            }
        }
    }
    // First seen and last changed.
    let mut pending: HashMap<PathBuf, (Instant, Instant)> = HashMap::new();
    while !folders.is_empty() && !sender.is_closed() {
        let mut events = vec![stop.0];
        events.extend(folders.iter().map(|folder| folder.changed.0));
        let timeout = if pending.is_empty() { INFINITE } else { QUIET.as_millis() as u32 / 2 };
        let result =
            unsafe { WaitForMultipleObjects(events.len() as u32, events.as_ptr(), 0, timeout) };
        if result == WAIT_OBJECT_0 {
            break;
        }
        let now = Instant::now();
        if result != WAIT_TIMEOUT {
            let index = result.wrapping_sub(WAIT_OBJECT_0 + 1) as usize;
            if index >= folders.len() {
                tracing::warn!("watching folders ended unexpectedly");
                break;
            }
            match folders[index].changes() {
                Ok(Some(changes)) => {
                    for (path, new) in changes.into_iter().filter(|(path, _)| wanted(path)) {
                        if let Some((_, changed)) = pending.get_mut(&path) {
                            *changed = now;
                        } else if new && pending.len() < MOST_PENDING {
                            pending.insert(path, (now, now));
                        } else if new {
                            let _ = sender.try_send(FolderEvent::Missed);
                        }
                    }
                }
                Ok(None) => {
                    let _ = sender.try_send(FolderEvent::Missed);
                }
                Err(error) => {
                    let folder = folders.swap_remove(index);
                    let _ = sender
                        .try_send(FolderEvent::Failed(folder.path.clone(), error.to_string()));
                }
            }
        }
        let mut ready = Vec::new();
        pending.retain(|path, (seen, changed)| {
            if now.duration_since(*changed) < QUIET {
                return true;
            }
            match finished(path) {
                Some(true) => {
                    ready.push(path.clone());
                    false
                }
                Some(false) => now.duration_since(*seen) < LONGEST_WRITE,
                None => false,
            }
        });
        if !ready.is_empty() {
            ready.sort();
            if sender.try_send(FolderEvent::New(ready)).is_err() {
                tracing::warn!("new files in a watched folder were left out");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_new_picture_is_reported_once_and_only_when_it_is_complete() -> std::io::Result<()> {
        let folder = std::env::temp_dir().join(format!("watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join("old.png"), b"old")?;
        let missing = folder.join("missing");
        let (watch, mut events) = FolderWatch::start(vec![missing.clone(), folder.clone()])?;
        assert!(matches!(events.blocking_recv(), Some(FolderEvent::Failed(path, _)) if path == missing));
        // The second folder is opened right after the failure was reported.
        std::thread::sleep(Duration::from_millis(100));
        let path = folder.join("new.PNG");
        let mut file = std::fs::File::create(&path)?;
        file.write_all(b"first")?;
        std::fs::write(folder.join("note.txt"), b"text")?;
        std::thread::sleep(QUIET * 2);
        assert!(events.try_recv().is_err(), "still being written");
        file.write_all(b"second")?;
        drop(file);
        let started = Instant::now();
        assert_eq!(events.blocking_recv(), Some(FolderEvent::New(vec![path])));
        assert!(started.elapsed() < Duration::from_secs(5));
        // Changing an old file or finishing a renamed download.
        std::fs::write(folder.join("old.png"), b"changed")?;
        std::fs::write(folder.join("clip.part"), b"video")?;
        std::fs::rename(folder.join("clip.part"), folder.join("clip.mp4"))?;
        assert_eq!(events.blocking_recv(), Some(FolderEvent::New(vec![folder.join("clip.mp4")])));
        drop(watch);
        assert_eq!(events.blocking_recv(), None, "the thread ends");
        std::fs::remove_dir_all(&folder)
    }
}
