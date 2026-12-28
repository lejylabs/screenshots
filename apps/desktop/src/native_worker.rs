//! Building blocks shared by every isolated native helper: private channel, process ownership
//! and owner-only files.
#[cfg(unix)]
#[path = "../../../crates/app-core/src/clipboard_input_budget.rs"]
pub(crate) mod budget;
#[cfg(target_os = "windows")]
#[path = "capture_schedule_private_windows.rs"]
pub(crate) mod private_file;
#[path = "capture_worker_transport.rs"]
pub(crate) mod transport;
#[cfg(unix)]
#[path = "capture_worker_unix.rs"]
pub(crate) mod unix;
#[cfg(target_os = "windows")]
#[path = "capture_worker_windows.rs"]
pub(crate) mod windows;
