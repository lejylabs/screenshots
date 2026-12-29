//! One operation-owned native process; cancellation never forgets a live owner.
#[cfg(any(unix, test))]
use anyhow::Context;
use anyhow::{Result, ensure};
use app_core::{CaptureError, NativeCaptureCall, NativeCaptureCheck, NativeCaptureReply};
use std::{
    ffi::OsString,
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use crate::native_worker::transport;
#[cfg(unix)]
use crate::native_worker::unix;
#[cfg(target_os = "windows")]
use crate::native_worker::windows;

#[cfg(target_os = "linux")]
#[path = "capture_portal_linux.rs"]
mod portal;
#[path = "capture_worker_protocol.rs"]
mod protocol;
#[cfg(target_os = "windows")]
pub(crate) fn drop_transport(command: &mut Command) -> Result<transport::Prepared> {
    transport::Prepared::new(command)
}
#[cfg(target_os = "windows")]
pub(crate) fn inherited_drop_transport() -> Result<(transport::Transport, [u8; 16], u32)> {
    transport::Transport::inherited()
}
#[cfg(unix)]
#[path = "capture_worker_video.rs"]
pub(crate) mod video;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "credential_worker.rs"]
mod credentials;

/// A worker started ahead of a capture that is certain to follow. It loads the display drivers,
/// then waits for its request and ends itself after a few seconds without one.
#[cfg(target_os = "windows")]
struct Standby {
    job: Job,
    transport: transport::Transport,
    nonce: [u8; 16],
    started: Instant,
}
#[cfg(target_os = "windows")]
static STANDBY: Mutex<Option<Standby>> = Mutex::new(None);
#[cfg(target_os = "windows")]
const STANDBY_ARGUMENT: &str = "__native-capture-standby";
/// Well below the worker's own limit, so a request never meets a leaving process.
#[cfg(target_os = "windows")]
const STANDBY_AGE: Duration = Duration::from_secs(3);
#[cfg(target_os = "windows")]
fn prepare() {
    // Held while starting: a capture that arrives meanwhile waits for this worker.
    let mut standby = lock(&STANDBY);
    if standby
        .as_ref()
        .is_some_and(|standby| standby.started.elapsed() < STANDBY_AGE)
    {
        return;
    }
    // Closing the job of an unused worker ends it.
    *standby = None;
    *standby = command_for(STANDBY_ARGUMENT).and_then(start_standby).ok();
}
#[cfg(target_os = "windows")]
fn start_standby(mut command: Command) -> Result<Standby> {
    let started = Instant::now();
    private_environment(&mut command);
    let prepared = transport::Prepared::new(&mut command)?;
    let job = launch(&mut command, &prepared)?;
    let (transport, nonce) = prepared.parent();
    Ok(Standby {
        job,
        transport,
        nonce,
        started,
    })
}
#[cfg(target_os = "windows")]
fn take_standby() -> Option<Standby> {
    lock(&STANDBY)
        .take()
        .filter(|standby| standby.started.elapsed() < STANDBY_AGE)
}

/// Called after CLI/desktop completion, before process exit can discard retained ownership.
pub(crate) fn drain_owned_workers() {
    #[cfg(target_os = "windows")]
    lock(&STANDBY).take();
    let pending = lock(&PENDING).take();
    if let Some(pending) = pending {
        if let Some(job) = lock(&pending.job).as_mut() {
            job.stop();
        }
        let _ = pending.thread.join();
        let mut slot = lock(&pending.job);
        if let Some(job) = slot.as_mut() {
            job.stop();
            // An uninterruptible kernel wait must keep this process and ownership alive.
            job.wait();
            if !job.family_done() {
                // Failed native cleanup proof must not release the last owner at process exit.
                loop {
                    std::thread::park();
                }
            }
        }
        slot.take();
        drop(slot);
        drop(pending._admission);
    }
}

const CHILD_ARGUMENT: &str = "__native-capture-worker";
const CLEANUP_GRACE: Duration = Duration::from_millis(250);
static BUSY: AtomicBool = AtomicBool::new(false);
/// Signal-handler safe; a successful caller must immediately exit without releasing this slot.
#[cfg(unix)]
pub(crate) fn reserve_signal_shutdown() -> bool {
    if BUSY
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return false;
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if !super::file_clipboard::reserve_signal_shutdown() {
        BUSY.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);
static RELEASED: Condvar = Condvar::new();
static HANDOFF: AtomicBool = AtomicBool::new(false);
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum AdmissionPriority {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    OptionalCredentials,
    CaptureEnumeration,
    Capture,
}
impl AdmissionPriority {
    fn capture(call: &NativeCaptureCall) -> Self {
        if call.is_enumeration() {
            Self::CaptureEnumeration
        } else {
            Self::Capture
        }
    }
}
struct Active {
    priority: AdmissionPriority,
    cancel: Arc<AtomicBool>,
}
struct Admission;
impl Drop for Admission {
    fn drop(&mut self) {
        let mut active = lock(&ACTIVE);
        active.take();
        BUSY.store(false, Ordering::Release);
        RELEASED.notify_all();
    }
}
struct Handoff;
impl Drop for Handoff {
    fn drop(&mut self) {
        HANDOFF.store(false, Ordering::Release);
    }
}
#[cfg(test)]
fn admit(
    call: &NativeCaptureCall,
    cancel: Arc<AtomicBool>,
    check: &NativeCaptureCheck<'_>,
    deadline: Instant,
) -> Result<Admission, CaptureError> {
    admit_priority(AdmissionPriority::capture(call), cancel, check, deadline)
}
fn admit_priority(
    priority: AdmissionPriority,
    cancel: Arc<AtomicBool>,
    check: &NativeCaptureCheck<'_>,
    deadline: Instant,
) -> Result<Admission, CaptureError> {
    refresh_pending()?;
    let mut active = lock(&ACTIVE);
    if !BUSY.load(Ordering::Acquire) {
        if HANDOFF.load(Ordering::Acquire) {
            return Err(CaptureError::NativeBusy);
        }
        if BUSY
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(CaptureError::NativeBusy);
        }
        *active = Some(Active { priority, cancel });
        return Ok(Admission);
    }
    if active
        .as_ref()
        .is_none_or(|active| priority <= active.priority)
        || HANDOFF
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return Err(CaptureError::NativeBusy);
    }
    let _handoff = Handoff;
    active
        .as_ref()
        .unwrap()
        .cancel
        .store(true, Ordering::Release);
    drop(active);
    let until = (Instant::now() + Duration::from_millis(500)).min(deadline);
    loop {
        check()?;
        refresh_pending()?;
        if Instant::now() >= until {
            return Err(CaptureError::NativeBusy);
        }
        let mut active = lock(&ACTIVE);
        if !BUSY.load(Ordering::Acquire) {
            if BUSY
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
            {
                return Err(CaptureError::NativeBusy);
            }
            *active = Some(Active { priority, cancel });
            return Ok(Admission);
        }
        let (guard, _) = RELEASED
            .wait_timeout(
                active,
                until
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(20)),
            )
            .unwrap_or_else(|poison| poison.into_inner());
        drop(guard);
    }
}
type SharedJob = Arc<Mutex<Option<Job>>>;
enum Operation {
    Still,
    #[cfg(target_os = "windows")]
    Prepared(Box<Standby>),
    #[cfg(unix)]
    Video(Box<video::Plan>),
}
struct Pending {
    thread: JoinHandle<()>,
    job: SharedJob,
    _admission: Admission,
}
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poison| poison.into_inner())
}

struct Job {
    #[cfg(unix)]
    child: std::process::Child,
    #[cfg(unix)]
    group: i32,
    #[cfg(unix)]
    completion: Option<std::os::fd::OwnedFd>,
    #[cfg(unix)]
    live_members: Option<Vec<i32>>,
    #[cfg(target_os = "windows")]
    child: windows::Process,
    #[cfg(target_os = "windows")]
    container: windows::Container,
    status: Option<bool>,
}
impl Job {
    fn wait_ready(&self, duration: Duration) {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            if let Some(completion) = &self.completion {
                let mut event = libc::pollfd {
                    fd: completion.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                unsafe {
                    libc::poll(
                        &mut event,
                        1,
                        duration.as_millis().min(i32::MAX as u128) as i32,
                    );
                }
                return;
            }
            // Only older kernels without pidfd support use a finite active fallback.
            std::thread::sleep(duration.min(Duration::from_millis(1)));
        }
        #[cfg(target_os = "macos")]
        {
            use std::os::fd::AsRawFd;
            if let Some(completion) = &self.completion {
                let timeout = libc::timespec {
                    tv_sec: duration.as_secs() as _,
                    tv_nsec: duration.subsec_nanos() as _,
                };
                let mut event: libc::kevent = unsafe { std::mem::zeroed() };
                unsafe {
                    libc::kevent(
                        completion.as_raw_fd(),
                        std::ptr::null(),
                        0,
                        &mut event,
                        1,
                        &timeout,
                    );
                }
                return;
            }
            std::thread::sleep(duration.min(Duration::from_millis(1)));
        }
        #[cfg(target_os = "windows")]
        self.child.wait_ready(duration);
    }
    fn stop(&mut self) {
        #[cfg(unix)]
        {
            // This leader remains waitable (possibly a zombie) until every group signal is done.
            if self.status.is_none() {
                unix::signal_owned_group(self.group);
            }
        }
        #[cfg(target_os = "windows")]
        {
            self.container.stop();
            self.child.kill();
        }
    }
    fn reaped(&mut self) -> bool {
        if self.status.is_none() {
            #[cfg(unix)]
            {
                if !matches!(unix::exited_without_reaping(self.group, false), Ok(true)) {
                    return false;
                }
                unix::signal_owned_group(self.group);
                match unix::live_members(self.group) {
                    Ok(members) if members.is_empty() => {
                        self.live_members = Some(members);
                        if let Ok(Some(status)) = self.child.try_wait() {
                            self.status = Some(status.success());
                        }
                    }
                    Ok(members) => {
                        self.live_members = Some(members);
                        return false;
                    }
                    Err(_) => {
                        self.live_members = None;
                        return false;
                    }
                }
            }
            #[cfg(target_os = "windows")]
            {
                if let Ok(Some(status)) = self.child.try_wait() {
                    self.status = Some(status);
                }
            }
        }
        self.status.is_some()
    }
    fn family_done(&mut self) -> bool {
        #[cfg(unix)]
        {
            self.reaped()
        }
        #[cfg(target_os = "windows")]
        {
            self.reaped() && self.container.empty().unwrap_or(false)
        }
    }
    fn wait(&mut self) {
        #[cfg(unix)]
        {
            if self.status.is_some() {
                return;
            }
            self.stop();
            if !matches!(unix::exited_without_reaping(self.group, true), Ok(true)) {
                return;
            }
            loop {
                if self.family_done() {
                    return;
                }
                let Some(members) = self
                    .live_members
                    .take()
                    .filter(|members| !members.is_empty())
                else {
                    return;
                };
                if !unix::wait_members(self.group, &members) {
                    return;
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Ok(status) = self.child.wait() {
                self.status = Some(status);
            }
        }
    }
}
fn refresh_pending() -> Result<(), CaptureError> {
    let mut pending = lock(&PENDING);
    let Some(value) = pending.as_ref() else {
        return Ok(());
    };
    if !value.thread.is_finished() {
        return Err(CaptureError::NativeCleanupPending);
    }
    let complete = {
        let mut job = lock(&value.job);
        if let Some(job) = job.as_mut() {
            job.stop();
            job.family_done()
        } else {
            true
        }
    };
    if !complete {
        return Err(CaptureError::NativeCleanupPending);
    }
    let value = pending.take().unwrap();
    drop(pending);
    let _ = value.thread.join();
    lock(&value.job).take();
    drop(value._admission);
    Ok(())
}
fn restrict_command_context(command: &mut Command, context: app_core::NativeCaptureContext) {
    #[cfg(target_os = "linux")]
    if context.wayland_session {
        command.env("XDG_SESSION_TYPE", "wayland");
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (command, context);
}
fn command() -> Result<Command> {
    command_for(CHILD_ARGUMENT)
}
fn command_for(argument: &str) -> Result<Command> {
    #[cfg(target_os = "linux")]
    let executable = std::path::PathBuf::from("/proc/self/exe");
    #[cfg(not(target_os = "linux"))]
    let executable = std::env::current_exe()?;
    let mut command = Command::new(executable);
    command
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command.env_remove(crate::task_clipboard::ENV);
    Ok(command)
}
#[cfg(target_os = "linux")]
fn command_wayland_context(command: &Command) -> bool {
    let value = |name: &str| {
        command
            .get_envs()
            .find(|(key, _)| *key == std::ffi::OsStr::new(name))
            .map(|(_, value)| value.map(std::ffi::OsStr::to_owned))
            .unwrap_or_else(|| std::env::var_os(name))
    };
    app_core::linux_wayland_markers(
        value("WAYLAND_DISPLAY").as_deref(),
        value("WAYLAND_SOCKET").as_deref(),
        value("XDG_SESSION_TYPE").as_deref(),
    )
}
#[cfg(target_os = "linux")]
fn admit_original_context(command: &Command, call: &NativeCaptureCall) -> Result<(), CaptureError> {
    if matches!(
        call,
        NativeCaptureCall::ClipboardImage {
            backend: app_core::NativeClipboardBackend::Automatic
        } | NativeCaptureCall::ClipboardInspect {
            backend: app_core::NativeClipboardBackend::Automatic,
            ..
        }
    ) && command_wayland_context(command)
    {
        return Err(CaptureError::Clipboard);
    }
    Ok(())
}
fn private_environment(command: &mut Command) {
    #[cfg(target_os = "linux")]
    let wayland_context = command_wayland_context(command);
    #[cfg(target_os = "linux")]
    let socket_descriptor = command
        .get_envs()
        .find(|(key, _)| *key == std::ffi::OsStr::new("WAYLAND_SOCKET"))
        .map(|(_, value)| value.map(std::ffi::OsStr::to_owned))
        .unwrap_or_else(|| std::env::var_os("WAYLAND_SOCKET"))
        .and_then(|v| v.to_str().and_then(|v| v.parse::<i32>().ok()))
        .filter(|fd| *fd >= 3);
    let overrides = command
        .get_envs()
        .map(|(key, value)| (key.to_owned(), value.map(std::ffi::OsStr::to_owned)))
        .collect::<Vec<_>>();
    let allowed = |key: &std::ffi::OsStr| {
        let key = key.to_string_lossy().to_uppercase();
        key.starts_with("LC_")
            || matches!(
                key.as_str(),
                "PATH"
                    | "PATHEXT"
                    | "HOME"
                    | "USER"
                    | "LOGNAME"
                    | "LANG"
                    | "TZ"
                    | "TMPDIR"
                    | "TMP"
                    | "TEMP"
                    | "DISPLAY"
                    | "XAUTHORITY"
                    | "WAYLAND_DISPLAY"
                    | "DBUS_SESSION_BUS_ADDRESS"
                    | "XDG_RUNTIME_DIR"
                    | "XDG_SESSION_TYPE"
                    | "XDG_SESSION_DESKTOP"
                    | "XDG_CURRENT_DESKTOP"
                    | "XDG_CONFIG_HOME"
                    | "XDG_CONFIG_DIRS"
                    | "XDG_DATA_HOME"
                    | "XDG_DATA_DIRS"
                    | "XDG_CACHE_HOME"
                    | "LD_LIBRARY_PATH"
                    | "DYLD_LIBRARY_PATH"
                    | "DYLD_FRAMEWORK_PATH"
                    | "PIPEWIRE_REMOTE"
                    | "PIPEWIRE_RUNTIME_DIR"
                    | "SPA_PLUGIN_DIR"
                    | "PIPEWIRE_MODULE_DIR"
                    | "MESA_SHADER_CACHE_DISABLE"
                    | "LIBGL_ALWAYS_SOFTWARE"
                    | "__CF_USER_TEXT_ENCODING"
                    | "SYSTEMROOT"
                    | "WINDIR"
                    | "SYSTEMDRIVE"
                    | "PROGRAMFILES"
                    | "PROGRAMFILES(X86)"
                    | "PROGRAMW6432"
                    | "USERPROFILE"
                    | "APPDATA"
                    | "LOCALAPPDATA"
                    | "HOMEDRIVE"
                    | "HOMEPATH"
                    | "NUMBER_OF_PROCESSORS"
                    | "PROCESSOR_ARCHITECTURE"
                    | "PROCESSOR_ARCHITEW6432"
                    | "OS"
            )
    };
    command.env_clear();
    for (key, value) in std::env::vars_os().filter(|(key, _)| allowed(key)) {
        command.env(key, value);
    }
    for (key, value) in overrides {
        #[cfg(test)]
        let test_metadata = key.to_string_lossy().starts_with("SHOTLET_");
        #[cfg(not(test))]
        let test_metadata = false;
        if let Some(value) = value {
            if allowed(&key) || test_metadata {
                command.env(key, value);
            }
        } else {
            command.env_remove(key);
        }
    }
    command.env_remove(crate::task_clipboard::ENV);
    #[cfg(target_os = "linux")]
    {
        // Freeze authority classification before removing an inherited descriptor name.
        if wayland_context {
            command.env("XDG_SESSION_TYPE", "wayland");
        }
        command.env_remove("WAYLAND_SOCKET");
        if let Some(fd) = socket_descriptor {
            use std::os::unix::process::CommandExt;
            unsafe {
                command.pre_exec(move || {
                    let flags = libc::fcntl(fd, libc::F_GETFD);
                    if flags < 0 {
                        let error = std::io::Error::last_os_error();
                        if error.raw_os_error() == Some(libc::EBADF) {
                            return Ok(());
                        }
                        return Err(error);
                    }
                    if libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
    }
}
fn launch(command: &mut Command, prepared: &transport::Prepared) -> Result<Job> {
    #[cfg(unix)]
    {
        let child = command.spawn()?;
        let group = i32::try_from(child.id()).context("Invalid native process identity")?;
        let completion = completion_event(group);
        let _ = prepared;
        Ok(Job {
            child,
            group,
            completion,
            live_members: None,
            status: None,
        })
    }
    #[cfg(target_os = "windows")]
    {
        let container = windows::container()?;
        let child = windows::spawn(command, &container, &prepared.child_handles())?;
        Ok(Job {
            child,
            container,
            status: None,
        })
    }
}
#[cfg(unix)]
fn completion_event(pid: i32) -> Option<std::os::fd::OwnedFd> {
    use std::os::fd::{AsRawFd, FromRawFd};
    #[cfg(target_os = "linux")]
    let descriptor = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32 };
    #[cfg(target_os = "macos")]
    let descriptor = unsafe { libc::kqueue() };
    if descriptor < 0 {
        return None;
    }
    let owned = unsafe { std::os::fd::OwnedFd::from_raw_fd(descriptor) };
    let flags = unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_GETFD) };
    if flags < 0
        || unsafe { libc::fcntl(owned.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
    {
        return None;
    }
    #[cfg(target_os = "macos")]
    {
        let event = libc::kevent {
            ident: pid as usize,
            filter: libc::EVFILT_PROC,
            flags: libc::EV_ADD | libc::EV_ONESHOT,
            fflags: libc::NOTE_EXIT,
            data: 0,
            udata: std::ptr::null_mut(),
        };
        if unsafe {
            libc::kevent(
                owned.as_raw_fd(),
                &event,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        } < 0
        {
            return None;
        }
    }
    Some(owned)
}
fn cleanup(job: &SharedJob, force: bool) -> (bool, bool) {
    let mut forced = force;
    if force && let Some(job) = lock(job).as_mut() {
        job.stop();
    }
    let until = Instant::now() + CLEANUP_GRACE;
    let natural = Instant::now() + Duration::from_millis(50);
    loop {
        let mut owned = lock(job);
        let Some(process) = owned.as_mut() else {
            return (true, !forced);
        };
        if process.family_done() {
            let success = process.status == Some(true) && !forced;
            owned.take();
            return (true, success);
        }
        if process.status.is_some() {
            #[cfg(target_os = "windows")]
            {
                // Job accounting may lag a signaled root. Stop any remaining family
                // through the owned Job, then allow its existing cleanup grace to settle.
                process.stop();
                if Instant::now() >= until {
                    return (false, false);
                }
                drop(owned);
                std::thread::sleep(
                    Duration::from_millis(2).min(until.saturating_duration_since(Instant::now())),
                );
                continue;
            }
            #[cfg(not(target_os = "windows"))]
            return (false, false);
        }
        if !forced && Instant::now() >= natural {
            process.stop();
            forced = true;
        }
        if Instant::now() >= until {
            break;
        }
        process.wait_ready(
            until
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(20)),
        );
        drop(owned);
    }
    (false, false)
}
fn coordinate(
    mut command: Command,
    call: NativeCaptureCall,
    deadline: Instant,
    cancel: Arc<AtomicBool>,
    owned: SharedJob,
    #[cfg_attr(windows, allow(unused_mut))] mut operation: Operation,
) -> Result<NativeCaptureReply, CaptureError> {
    let error = |_: anyhow::Error| {
        CaptureError::Backend("Native capture helper failed or returned invalid data".into())
    };
    let check = || {
        if Instant::now() >= deadline {
            Err(CaptureError::NativeTimeout)
        } else if cancel.load(Ordering::Acquire) {
            Err(CaptureError::NativeCanceled)
        } else {
            Ok(())
        }
    };
    check()?;
    #[cfg(target_os = "linux")]
    admit_original_context(&command, &call)?;
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut start = |operation: &mut Operation| -> Result<_, CaptureError> {
        #[cfg(not(unix))]
        let _ = operation;
        private_environment(&mut command);
        let prepared = transport::Prepared::new(&mut command).map_err(error)?;
        #[cfg(unix)]
        if let Operation::Video(plan) = operation {
            plan.prepare(&mut command, &prepared.nonce).map_err(error)?;
        }
        check()?;
        let job = launch(&mut command, &prepared).map_err(error)?;
        *lock(&owned) = Some(job);
        #[cfg(unix)]
        if let Operation::Video(plan) = operation {
            plan.after_launch();
        }
        Ok(prepared.parent())
    };
    #[cfg(not(target_os = "windows"))]
    let (transport, nonce) = start(&mut operation)?;
    #[cfg(target_os = "windows")]
    let (transport, nonce) = match operation {
        Operation::Prepared(standby) => {
            *lock(&owned) = Some(standby.job);
            (standby.transport, standby.nonce)
        }
        mut operation => start(&mut operation)?,
    };
    let mut io = transport::ActiveIo {
        transport,
        deadline,
        check: &check,
    };
    let exchange = |io: &mut transport::ActiveIo<'_>| -> Result<NativeCaptureReply> {
        protocol::handshake(io, protocol::HELLO, &nonce)?;
        protocol::expect_handshake(io, protocol::ACK, &nonce)?;
        protocol::request(io, &call)?;
        protocol::read_reply(io, &call)
    };
    #[cfg(unix)]
    let result = match operation {
        Operation::Video(plan) => plan.exchange(&mut io, &nonce, &owned, cancel.clone(), deadline),
        Operation::Still => exchange(&mut io),
    };
    #[cfg(not(unix))]
    let result = exchange(&mut io);
    drop(io);
    let mut result = match result {
        Ok(reply) => Ok(reply),
        Err(failure) => Err(check().err().unwrap_or_else(|| {
            failure
                .downcast::<CaptureError>()
                .unwrap_or_else(|_| error(anyhow::anyhow!("native operation failed")))
        })),
    };
    if let Err(canceled) = check() {
        result = Err(canceled);
    }
    finish_owned(result, &owned)
}
fn finish_owned<T>(
    mut result: Result<T, CaptureError>,
    owned: &SharedJob,
) -> Result<T, CaptureError> {
    let (complete, clean_success) = cleanup(owned, result.is_err());
    if !complete {
        // Drop any completed/partial result before a kernel-pending reap can block.
        result = Err(CaptureError::NativeCleanupPending);
        let mut job = lock(owned);
        if let Some(process) = job.as_mut() {
            process.stop();
            process.wait();
            if process.family_done() {
                job.take();
            }
        }
    } else if result.is_ok() && !clean_success {
        result = Err(CaptureError::Backend(
            "Native helper did not exit cleanly".into(),
        ));
    }
    result
}

pub(crate) fn install() -> Result<()> {
    app_core::install_native_capture_executor(execute)?;
    #[cfg(target_os = "windows")]
    app_core::install_native_capture_preparation(prepare)?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    credentials::install()?;
    Ok(())
}
fn execute(
    call: NativeCaptureCall,
    check: &NativeCaptureCheck<'_>,
    context: app_core::NativeCaptureContext,
) -> Result<NativeCaptureReply, CaptureError> {
    if matches!(
        call,
        NativeCaptureCall::MacVideo { .. } | NativeCaptureCall::PortalVideo { .. }
    ) {
        return Err(CaptureError::Unsupported(
            "Native video requires its owned streaming plan",
        ));
    }
    let timeout = operation_timeout(&call);
    #[cfg(target_os = "windows")]
    let operation = match take_standby() {
        Some(standby) => Operation::Prepared(Box::new(standby)),
        None => Operation::Still,
    };
    #[cfg(not(target_os = "windows"))]
    let operation = Operation::Still;
    execute_operation(
        move || {
            let mut command = command().map_err(|_| {
                CaptureError::Backend("Native worker executable unavailable".into())
            })?;
            restrict_command_context(&mut command, context);
            Ok(command)
        },
        call,
        check,
        timeout,
        operation,
    )
}
fn operation_timeout(call: &NativeCaptureCall) -> Duration {
    if matches!(call, NativeCaptureCall::HideCaptureWindow { .. }) {
        return Duration::from_secs(3);
    }
    if let NativeCaptureCall::PortalVideo { request } = call {
        return Duration::from_secs(150 + u64::from(request.seconds));
    }
    if let NativeCaptureCall::PortalScroll { request } = call {
        return Duration::from_millis(
            150_000 + u64::from(request.frames.saturating_sub(1)) * u64::from(request.interval_ms),
        );
    }
    if let NativeCaptureCall::MacVideo { request } = call {
        return Duration::from_secs(u64::from(request.seconds) + 10);
    }
    if matches!(
        call,
        NativeCaptureCall::ClipboardImage { .. }
            | NativeCaptureCall::ClipboardInspect { .. }
            | NativeCaptureCall::NativeDrop { .. }
    ) {
        Duration::from_secs(5)
    } else if matches!(
        call,
        NativeCaptureCall::Portal { .. } | NativeCaptureCall::MacScroll { .. }
    ) {
        Duration::from_secs(120)
    } else if call.is_enumeration() {
        Duration::from_secs(5)
    } else {
        Duration::from_secs(20)
    }
}
#[cfg(test)]
fn execute_command(
    command: Command,
    call: NativeCaptureCall,
    check: &NativeCaptureCheck<'_>,
    timeout: Duration,
) -> Result<NativeCaptureReply, CaptureError> {
    execute_factory(move || Ok(command), call, check, timeout)
}
#[cfg(test)]
fn execute_factory(
    factory: impl FnOnce() -> Result<Command, CaptureError> + Send + 'static,
    call: NativeCaptureCall,
    check: &NativeCaptureCheck<'_>,
    timeout: Duration,
) -> Result<NativeCaptureReply, CaptureError> {
    execute_operation(factory, call, check, timeout, Operation::Still)
}
fn execute_operation(
    factory: impl FnOnce() -> Result<Command, CaptureError> + Send + 'static,
    call: NativeCaptureCall,
    check: &NativeCaptureCheck<'_>,
    timeout: Duration,
    operation: Operation,
) -> Result<NativeCaptureReply, CaptureError> {
    check()?;
    call.validate()?;
    let priority = AdmissionPriority::capture(&call);
    execute_owned(priority, check, timeout, move |deadline, cancel, job| {
        factory().and_then(|command| coordinate(command, call, deadline, cancel, job, operation))
    })
}
fn execute_owned<T: Send + 'static>(
    priority: AdmissionPriority,
    check: &NativeCaptureCheck<'_>,
    timeout: Duration,
    coordinate: impl FnOnce(Instant, Arc<AtomicBool>, SharedJob) -> Result<T, CaptureError>
    + Send
    + 'static,
) -> Result<T, CaptureError> {
    check()?;
    let deadline = Instant::now() + timeout;
    let cancel = Arc::new(AtomicBool::new(false));
    let admission = admit_priority(priority, cancel.clone(), check, deadline)?;
    let worker_cancel = cancel.clone();
    let job: SharedJob = Arc::new(Mutex::new(None));
    let worker_job = job.clone();
    let (sender, receiver) = mpsc::sync_channel(1);
    let thread = std::thread::Builder::new()
        .name("native-capture-job".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let result = coordinate(deadline, worker_cancel, worker_job);
            let _ = sender.send(result);
        })
        .map_err(|_| CaptureError::Backend("Cannot start native capture coordinator".into()))?;
    let mut outcome = None;
    let mut canceled = None;
    let mut abort_until = None;
    loop {
        if canceled.is_none() {
            if let Err(error) = check() {
                canceled = Some(error);
            } else if cancel.load(Ordering::Acquire) {
                canceled = Some(CaptureError::NativeCanceled);
            } else if Instant::now() >= deadline {
                canceled = Some(CaptureError::NativeTimeout);
            }
            if canceled.is_some() {
                cancel.store(true, Ordering::Release);
                abort_until = Some(Instant::now() + CLEANUP_GRACE);
            }
        }
        if thread.is_finished()
            && let Some(result) = outcome.take()
        {
            let complete = lock(&job).as_mut().is_none_or(|job| job.family_done());
            if complete {
                let _ = thread.join();
                lock(&job).take();
                drop(admission);
                return if let Some(error) = canceled {
                    Err(error)
                } else {
                    result
                };
            }
            *lock(&PENDING) = Some(Pending {
                thread,
                job,
                _admission: admission,
            });
            return Err(CaptureError::NativeCleanupPending);
        }
        if abort_until.is_some_and(|until| Instant::now() >= until) {
            cancel.store(true, Ordering::Release);
            if let Ok(mut slot) = job.try_lock()
                && let Some(job) = slot.as_mut()
            {
                job.stop();
            }
            *lock(&PENDING) = Some(Pending {
                thread,
                job,
                _admission: admission,
            });
            return Err(CaptureError::NativeCleanupPending);
        }
        if outcome.is_some() {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        }
        match receiver.recv_timeout(Duration::from_millis(10)) {
            Ok(result) => outcome = Some(result),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                cancel.store(true, Ordering::Release);
                if let Ok(mut slot) = job.try_lock()
                    && let Some(job) = slot.as_mut()
                {
                    job.stop();
                }
                outcome = Some(Err(CaptureError::Backend(
                    "Native capture coordinator failed".into(),
                )));
            }
        }
    }
}

pub(crate) fn try_child(arguments: &[OsString]) -> Result<bool> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if credentials::try_child(arguments)? {
        return Ok(true);
    }
    #[cfg(target_os = "windows")]
    let standby = arguments.first().is_some_and(|value| value == STANDBY_ARGUMENT);
    #[cfg(not(target_os = "windows"))]
    let standby = false;
    if !standby
        && arguments
            .first()
            .is_none_or(|value| value != CHILD_ARGUMENT)
    {
        return Ok(false);
    }
    ensure!(
        arguments.len() == 1,
        "Private native worker arguments are invalid"
    );
    serve(standby).map_err(|_| anyhow::anyhow!("Private native capture worker failed"))?;
    Ok(true)
}
fn serve(standby: bool) -> Result<()> {
    let (transport, nonce, parent) = transport::Transport::inherited()?;
    if standby {
        // Loads the display drivers a capture needs; the list itself is read again later.
        let _ = NativeCaptureCall::Displays.run_inline(parent);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut io = transport::ActiveIo {
        transport,
        deadline,
        check: &|| Ok(()),
    };
    protocol::expect_handshake(&mut io, protocol::HELLO, &nonce)?;
    protocol::handshake(&mut io, protocol::ACK, &nonce)?;
    let call = protocol::read_request(&mut io)?;
    io.deadline = Instant::now() + operation_timeout(&call);
    #[cfg(target_os = "macos")]
    let lifeline = transport::Lifeline::new(parent)?;
    #[cfg(target_os = "macos")]
    if let NativeCaptureCall::MacVideo { request } = call {
        return video::serve(request, &mut io, &nonce, parent);
    }
    #[cfg(target_os = "linux")]
    if let NativeCaptureCall::PortalVideo { request } = call {
        return video::serve_portal(request, &mut io, &nonce, parent);
    }
    let result = match call {
        #[cfg(target_os = "linux")]
        NativeCaptureCall::PortalScroll { request } => portal::scroll(request, io.deadline),
        #[cfg(target_os = "linux")]
        NativeCaptureCall::Portal { source, cursor } => {
            portal::capture(source, cursor, io.deadline)
                .map(|frame| NativeCaptureReply::Frames(vec![frame]))
        }
        call => call.run_inline(parent),
    };
    match result {
        Ok(reply) => protocol::reply(&mut io, reply)?,
        Err(error) => protocol::failure(&mut io, &error)?,
    }
    #[cfg(target_os = "macos")]
    drop(lifeline);
    drop(io);
    // The complete reply is in the pipe, and the parent waits for this process to be gone. Windows
    // releases everything it owns; saying goodbye to every loaded library first only takes time.
    #[cfg(target_os = "windows")]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), 0);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    include!("capture_worker_context_tests.rs");
    use super::*;
    use std::path::{Path, PathBuf};
    const MODE: &str = "SHOTLET_CAPTURE_WORKER_FIXTURE";
    const MARKER: &str = "SHOTLET_CAPTURE_WORKER_MARKER";
    static SERIAL: Mutex<()> = Mutex::new(());
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let value = Self(
                std::env::temp_dir()
                    .join(format!("shotlet-native-job-{}", uuid::Uuid::new_v4())),
            );
            std::fs::create_dir(&value.0).unwrap();
            value
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn call() -> NativeCaptureCall {
        NativeCaptureCall::Batch {
            requests: vec![app_core::CaptureRequest::Region {
                display_id: "fixture".into(),
                x: 0,
                y: 0,
                width: 2,
                height: 1,
            }],
            options: Default::default(),
        }
    }
    #[test]
    fn explicit_portal_consent_has_a_finite_separate_deadline_policy() {
        let call = NativeCaptureCall::Portal {
            source: app_core::PortalCaptureSource::Window,
            cursor: app_core::PortalCaptureCursor::Exclude,
        };
        assert_eq!(operation_timeout(&call), Duration::from_secs(120));
        assert_eq!(
            operation_timeout(&NativeCaptureCall::Displays),
            Duration::from_secs(5)
        );
        assert_eq!(operation_timeout(&self::call()), Duration::from_secs(20));
    }
    fn fake_command(mode: &str, marker: Option<&Path>) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "capture_worker::tests::worker_fixture",
                "--nocapture",
            ])
            .env(MODE, mode)
            .env_remove(crate::task_clipboard::ENV)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(marker) = marker {
            command.env(MARKER, marker);
        }
        command
    }
    #[cfg(unix)]
    fn video_plan(marker: PathBuf) -> video::Plan {
        let request = app_core::MacVideoRequest {
            display: 7,
            region: app_core::PixelRegion {
                x: 0,
                y: 0,
                width: 2,
                height: 2,
            },
            seconds: 1,
            fps: 3,
            cursor: false,
            microphone: false,
        };
        video::Plan::new(request,Box::new(move|group,input,flag,deadline,ready|{
            let result=(||->Result<()>{
                let cancellation=crate::record::unix::Cancellation::with_flag(flag)?;
                let mut encoder=crate::test_peer::command("exact-frames");encoder.arg(&marker).arg(group.to_string());
                crate::record::unix::borrowed_group_engine(encoder,false,&cancellation,deadline,None,crate::record::unix::BorrowedGroup{group,stdin:Some(input),ready:Some(ready)})?;
                let mut probe=crate::test_peer::command("probe");probe.arg(&marker).arg(group.to_string());
                crate::record::unix::borrowed_group_engine(probe,true,&cancellation,deadline,None,crate::record::unix::BorrowedGroup{group,stdin:None,ready:None})?;Ok(())
            })();result.map_err(|_|CaptureError::Backend("Private encoder/probe failed".into()))
        })).unwrap()
    }
    #[cfg(unix)]
    #[test]
    fn finite_video_preserves_its_source_group_through_encoder_and_probe_flush() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let output = folder.0.join("raw");
        let plan = video_plan(output.clone());
        let call = plan.call.clone();
        let reply = execute_operation(
            || Ok(fake_command("video", None)),
            call,
            &|| Ok(()),
            Duration::from_secs(5),
            Operation::Video(Box::new(plan)),
        )
        .unwrap();
        let NativeCaptureReply::MacVideo { summary } = reply else {
            panic!("Wrong native video summary")
        };
        assert_eq!(summary.frames, 3);
        assert_eq!(std::fs::read(output).unwrap().len(), 48);
        assert!(!BUSY.load(Ordering::Acquire));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn mac_lifeline_preserves_normal_video_start_and_finish_control_packets() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        // worker_fixture arms the production Mac Lifeline before VIDEO_READY.
        // Each run sends START while it waits, then FINISH after probe flush.
        for index in 0..8 {
            let output = folder.0.join(format!("normal-{index}.raw"));
            let plan = video_plan(output.clone());
            let reply = execute_operation(
                || Ok(fake_command("video", None)),
                plan.call.clone(),
                &|| Ok(()),
                Duration::from_secs(5),
                Operation::Video(Box::new(plan)),
            )
            .unwrap();
            assert!(
                matches!(reply, NativeCaptureReply::MacVideo { summary } if summary.frames == 3)
            );
            assert_eq!(std::fs::read(output).unwrap().len(), 48);
            settle();
            assert!(!BUSY.load(Ordering::Acquire));
        }
    }
    #[cfg(unix)]
    #[test]
    fn truncated_or_stalled_video_cannot_publish_or_leave_a_replacement_job() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        for mode in ["video_truncated", "video_hang"] {
            let output = folder.0.join(mode);
            let plan = video_plan(output.clone());
            let call = plan.call.clone();
            let result = execute_operation(
                move || Ok(fake_command(mode, None)),
                call,
                &|| Ok(()),
                Duration::from_millis(350),
                Operation::Video(Box::new(plan)),
            );
            assert!(result.is_err());
            settle();
            assert!(!output.exists());
            assert!(!BUSY.load(Ordering::Acquire));
        }
    }
    #[cfg(unix)]
    #[test]
    #[ignore = "explicit optional installed FFmpeg raw-video/GIF/audio pipeline; generated data only"]
    fn owned_video_pipeline_roundtrips_real_codecs_and_exact_synthetic_audio() -> Result<()> {
        use crate::record::{Options, OutputFormat};
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        for (name, format, audio) in [
            ("silent.mkv", OutputFormat::Matroska, false),
            ("audio.mkv", OutputFormat::Matroska, true),
            ("animation.gif", OutputFormat::Gif, false),
        ] {
            let output = folder.0.join(name);
            let stage = output.clone();
            let request = app_core::MacVideoRequest {
                display: 7,
                region: app_core::PixelRegion {
                    x: 0,
                    y: 0,
                    width: 2,
                    height: 2,
                },
                seconds: 1,
                fps: 3,
                cursor: false,
                microphone: false,
            };
            let plan = video::Plan::new(
                request,
                Box::new(move |group, input, flag, deadline, ready| {
                    let result = (|| -> Result<()> {
                        let cancellation = crate::record::unix::Cancellation::with_flag(flag)?;
                        let audio = if audio {
                            Some(crate::audio_record::AudioInput::new("test", None, Some(1))?)
                        } else {
                            None
                        };
                        let options = Options {
                            mode: "test",
                            destination: &stage,
                            seconds: 1,
                            fps: 3,
                            width: 2,
                            height: 2,
                            x: 0,
                            y: 0,
                            format,
                            cursor: None,
                            display: None,
                            audio,
                        };
                        crate::record::unix::borrowed_group_engine(
                            crate::record::unix::raw_encoder(&options, &stage),
                            false,
                            &cancellation,
                            deadline,
                            None,
                            crate::record::unix::BorrowedGroup {
                                group,
                                stdin: Some(input),
                                ready: Some(ready),
                            },
                        )?;
                        let mut probe = Command::new("ffprobe");
                        probe.args(["-v","error","-protocol_whitelist","file","-f",format.container(),"-count_frames","-show_entries","stream=codec_name,codec_type,width,height,avg_frame_rate,nb_read_frames,duration,sample_rate,channels,bits_per_sample:format=format_name","-of","json","-i"]).arg(&stage);
                        let bytes = crate::record::unix::borrowed_group_engine(
                            probe,
                            true,
                            &cancellation,
                            deadline,
                            None,
                            crate::record::unix::BorrowedGroup {
                                group,
                                stdin: None,
                                ready: None,
                            },
                        )?;
                        crate::record::verify_probe(&bytes, &options)?;
                        if audio.is_some() {
                            let bytes = crate::record::unix::borrowed_group_engine(
                                crate::record::audio_sample_probe(&stage, false),
                                true,
                                &cancellation,
                                deadline,
                                None,
                                crate::record::unix::BorrowedGroup {
                                    group,
                                    stdin: None,
                                    ready: None,
                                },
                            )?;
                            crate::record::verify_audio_samples(&bytes, 1)?;
                        }
                        Ok(())
                    })();
                    result.map_err(|_| {
                        CaptureError::Backend("Private generated codec verification failed".into())
                    })
                }),
            )?;
            let call = NativeCaptureCall::MacVideo { request };
            execute_operation(
                || Ok(fake_command("video", None)),
                call,
                &|| Ok(()),
                Duration::from_secs(8),
                Operation::Video(Box::new(plan)),
            )?;
            let mut decode = Command::new("ffmpeg");
            decode
                .args([
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file,pipe",
                    "-f",
                    format.container(),
                    "-i",
                ])
                .arg(&output)
                .args([
                    "-map",
                    "0:v:0",
                    "-pix_fmt",
                    "bgra",
                    "-f",
                    "rawvideo",
                    "-fps_mode",
                    "passthrough",
                    "pipe:1",
                ]);
            let cancellation = crate::record::unix::Cancellation::new()?;
            let bytes = crate::record::unix::engine(
                decode,
                true,
                &cancellation,
                Instant::now() + Duration::from_secs(5),
            )?;
            let mut expected = [[0u8, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]]
                .into_iter()
                .flat_map(|pixel| pixel.repeat(4))
                .collect::<Vec<_>>();
            if format == OutputFormat::Gif {
                // GIF is intentionally RGB8/quantized. Independently read its
                // global palette and require the nearest declared palette color.
                let gif = std::fs::read(&output)?;
                ensure!(
                    gif.len() >= 13 && gif[10] & 128 != 0,
                    "Generated GIF has no global palette"
                );
                let count = 1usize << ((gif[10] & 7) + 1);
                let palette = gif
                    .get(13..13 + count * 3)
                    .context("Generated GIF palette is truncated")?;
                for pixel in expected.as_chunks_mut::<4>().0 {
                    let nearest = palette
                        .as_chunks::<3>().0.iter()
                        .min_by_key(|color| {
                            let dr = i32::from(color[0]) - i32::from(pixel[2]);
                            let dg = i32::from(color[1]) - i32::from(pixel[1]);
                            let db = i32::from(color[2]) - i32::from(pixel[0]);
                            dr * dr + dg * dg + db * db
                        })
                        .unwrap();
                    pixel[..3].copy_from_slice(&[nearest[2], nearest[1], nearest[0]]);
                }
            }
            ensure!(
                bytes == expected,
                "Actual {name} codec changed generated test pixels ({} bytes, expected {})",
                bytes.len(),
                expected.len()
            );
        }
        Ok(())
    }
    fn frame() -> app_core::CapturedImage {
        app_core::CapturedImage {
            desktop_layout: None,
            display_id: "fixture".into(),
            window_id: None,
            width: 2,
            height: 1,
            png_path: PathBuf::new(),
            pixels: Arc::new(
                image::RgbaImage::from_raw(2, 1, vec![7, 11, 13, 0, 17, 19, 23, 255]).unwrap(),
            ),
            elapsed_ms: 1,
            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
            display_geometry: None,
        }
    }
    #[test]
    fn native_worker_environment_drops_unneeded_credentials_and_clipboard_capabilities() {
        let mut command = fake_command("success", None);
        command
            .env("AWS_SECRET_ACCESS_KEY", "generated-test-secret")
            .env(crate::task_clipboard::ENV, "generated-stale-descriptor");
        private_environment(&mut command);
        assert!(
            !command
                .get_envs()
                .any(|(key, value)| key == "AWS_SECRET_ACCESS_KEY" && value.is_some())
        );
        assert!(
            !command
                .get_envs()
                .any(|(key, value)| key == crate::task_clipboard::ENV && value.is_some())
        );
        assert!(
            command
                .get_envs()
                .any(|(key, value)| key == MODE && value == Some(std::ffi::OsStr::new("success")))
        );
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn descriptor_only_wayland_context_is_rejected_before_sanitized_worker_launch() {
        let _serial = lock(&SERIAL);
        settle();
        let marker = std::env::temp_dir().join(format!(
            "shotlet-wayland-context-{}",
            uuid::Uuid::new_v4()
        ));
        let mut command = fake_command("success", Some(&marker));
        command
            .env("WAYLAND_SOCKET", "not-forwarded")
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XDG_SESSION_TYPE");
        let error = execute_command(
            command,
            NativeCaptureCall::ClipboardInspect {
                kind: app_core::ClipboardInspectKind::Text,
                backend: app_core::NativeClipboardBackend::Automatic,
            },
            &|| Ok(()),
            Duration::from_secs(5),
        )
        .err()
        .unwrap();
        assert!(matches!(error, CaptureError::Clipboard));
        assert!(!marker.exists());
        settle();
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn original_wayland_descriptor_is_not_forwarded_but_context_is_frozen() {
        use std::os::fd::AsRawFd;
        let _serial = lock(&SERIAL);
        settle();
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let descriptor = socket.as_raw_fd();
        let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags & !libc::FD_CLOEXEC) },
            0
        );
        let mut command = fake_command("wayland_descriptor_closed", None);
        command
            .env("WAYLAND_SOCKET", descriptor.to_string())
            .env("SHOTLET_ORIGINAL_WAYLAND_FD", descriptor.to_string())
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("XDG_SESSION_TYPE");
        let result = execute_command(command, call(), &|| Ok(()), Duration::from_secs(5));
        assert_eq!(unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags) }, 0);
        assert!(result.is_ok(), "{:?}", result.err());
        settle();
    }
    #[test]
    fn worker_fixture() -> Result<()> {
        let Ok(mode) = std::env::var(MODE) else {
            return Ok(());
        };
        #[cfg_attr(windows, allow(unused_variables))]
        let (transport, nonce, parent) = transport::Transport::inherited()?;
        let mut io = transport::ActiveIo {
            transport,
            deadline: Instant::now() + Duration::from_secs(10),
            check: &|| Ok(()),
        };
        protocol::expect_handshake(&mut io, protocol::HELLO, &nonce)?;
        protocol::handshake(&mut io, protocol::ACK, &nonce)?;
        #[cfg_attr(windows, allow(unused_variables))]
        let fixture_call = protocol::read_request(&mut io)?;
        #[cfg(target_os = "macos")]
        let _lifeline = transport::Lifeline::new(parent)?;
        if let Some(marker) = std::env::var_os(MARKER) {
            std::fs::write(marker, std::process::id().to_string())?;
        }
        #[cfg(unix)]
        if let NativeCaptureCall::MacVideo { request } = fixture_call {
            return video::fixture(request, &mut io, &nonce, parent, &mode);
        }
        match mode.as_str() {
            #[cfg(target_os = "windows")]
            "sent_flood" => windows_sent_flood_fixture()?,
            "hang" => loop {
                std::thread::park();
            },
            #[cfg(unix)]
            "descendant" | "exit_descendant" => {
                let descendant = unsafe { libc::fork() };
                ensure!(descendant >= 0, "Cannot create owned descendant");
                if descendant == 0 {
                    // The generated descendant needs no IO, including duplicated lifeline ends.
                    for fd in 3..4096 {
                        unsafe {
                            libc::close(fd);
                        }
                    }
                    loop {
                        unsafe {
                            libc::pause();
                        }
                    }
                }
                if let Some(marker) = std::env::var_os(MARKER) {
                    std::fs::write(
                        Path::new(&marker).with_extension("descendant"),
                        descendant.to_string(),
                    )?;
                }
                if mode == "exit_descendant" {
                    protocol::reply(&mut io, NativeCaptureReply::Frames(vec![frame()]))?;
                } else {
                    loop {
                        std::thread::park();
                    }
                }
            }
            "malformed" => {
                use std::io::Write;
                io.write_all(b"not-a-native-frame")?;
            }
            "truncated" => {
                use std::io::Write;
                let mut bytes = Vec::new();
                protocol::reply(&mut bytes, NativeCaptureReply::Frames(vec![frame()]))?;
                io.write_all(&bytes[..bytes.len() - 1])?;
            }
            "slow" => {
                std::thread::sleep(Duration::from_millis(250));
                protocol::reply(&mut io, NativeCaptureReply::Frames(vec![frame()]))?;
            }
            #[cfg(target_os = "linux")]
            "wayland_session_context" => {
                ensure!(
                    std::env::var_os("WAYLAND_SOCKET").is_none(),
                    "Raw Wayland descriptor escaped"
                );
                ensure!(
                    std::env::var_os("XDG_SESSION_TYPE") == Some("wayland".into()),
                    "Owned session context was lost"
                );
                ensure!(
                    !app_core::CaptureBackend::capabilities(&app_core::XcapBackend::new(
                        PathBuf::new()
                    ))
                    .capture_display,
                    "Worker session context allowed an XWayland display capture"
                );
                protocol::reply(&mut io, NativeCaptureReply::Frames(vec![frame()]))?;
            }
            #[cfg(target_os = "linux")]
            "wayland_descriptor_closed" => {
                ensure!(
                    std::env::var_os("WAYLAND_SOCKET").is_none(),
                    "Raw Wayland descriptor environment escaped"
                );
                ensure!(
                    std::env::var_os("XDG_SESSION_TYPE") == Some("wayland".into()),
                    "Frozen Wayland context was lost"
                );
                let descriptor =
                    std::env::var("SHOTLET_ORIGINAL_WAYLAND_FD")?.parse::<i32>()?;
                ensure!(
                    unsafe { libc::fcntl(descriptor, libc::F_GETFD) } < 0
                        && std::io::Error::last_os_error().raw_os_error() == Some(libc::EBADF),
                    "Original Wayland descriptor was inherited"
                );
                protocol::reply(&mut io, NativeCaptureReply::Frames(vec![frame()]))?;
            }
            "success" => protocol::reply(&mut io, NativeCaptureReply::Frames(vec![frame()]))?,
            "inventory" => protocol::reply(
                &mut io,
                NativeCaptureReply::Inventory(app_core::NativeSourceInventory {
                    displays: Ok(vec![app_core::DisplayInfo {
                        mac_coordinates: None,
                        id: "fixture".into(),
                        name: "private fixture".into(),
                        x: 0,
                        y: 0,
                        width: 2,
                        height: 1,
                        scale_factor: 1.0,
                        rotation: 0.0,
                        is_primary: true,
                    }]),
                    windows: Err(CaptureError::Unsupported("fixture window listing")),
                }),
            )?,
            "descriptor" => {
                let mut probe = Command::new(std::env::current_exe()?);
                probe
                    .args([
                        "--exact",
                        "capture_worker::tests::descriptor_probe",
                        "--nocapture",
                    ])
                    .env("SHOTLET_NATIVE_DESCRIPTOR_PROBE", "1")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                #[cfg(unix)]
                {
                    use std::os::fd::AsRawFd;
                    let mut info: libc::stat = unsafe { std::mem::zeroed() };
                    ensure!(
                        unsafe { libc::fstat(io.transport.stream.as_raw_fd(), &mut info) } == 0,
                        "Cannot inspect owned channel"
                    );
                    probe.env(
                        "SHOTLET_NATIVE_DESCRIPTOR_INODE",
                        info.st_ino.to_string(),
                    );
                }
                ensure!(
                    probe.status()?.success(),
                    "Grandchild inherited private native channel"
                );
                protocol::reply(&mut io, NativeCaptureReply::Frames(vec![frame()]))?;
            }
            _ => anyhow::bail!("Unknown owned fixture mode"),
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    fn windows_sent_flood_fixture() -> Result<()> {
        use windows_sys::Win32::{
            Foundation::*, System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*,
        };
        static HANDLED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        const MESSAGE: u32 = WM_APP + 74;
        unsafe extern "system" fn procedure(
            window: HWND,
            message: u32,
            w: WPARAM,
            l: LPARAM,
        ) -> LRESULT {
            if message == MESSAGE {
                HANDLED.fetch_add(1, Ordering::Relaxed);
                return 0;
            }
            unsafe { DefWindowProcW(window, message, w, l) }
        }
        let class = "ShotletOwnedSentFlood"
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let definition = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            lpfnWndProc: Some(procedure),
            ..Default::default()
        };
        ensure!(
            unsafe { RegisterClassW(&definition) } != 0,
            "Cannot register owned flood fixture"
        );
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        ensure!(!window.is_null(), "Cannot create owned flood fixture");
        for index in 0..8 {
            let window = window as usize;
            let marker =
                std::env::var_os(MARKER).map(|p| PathBuf::from(p).with_extension("messages"));
            std::thread::Builder::new()
                .stack_size(128 * 1024)
                .spawn(move || {
                    let mut reported = false;
                    loop {
                        // Synchronous sends bound outstanding native messages to8,
                        // while continuously replenishing nonqueued dispatch work.
                        unsafe {
                            SendMessageTimeoutW(
                                window as HWND,
                                MESSAGE,
                                0,
                                0,
                                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                                50,
                                std::ptr::null_mut(),
                            );
                        }
                        let count = HANDLED.load(Ordering::Relaxed);
                        if index == 0 && !reported && count >= 128 {
                            if let Some(path) = &marker {
                                let _ = std::fs::write(path, count.to_string());
                            }
                            reported = true;
                        }
                    }
                })?;
        }
        let mut message = MSG::default();
        loop {
            unsafe {
                PeekMessageW(&mut message, window, 0, 0, PM_REMOVE);
            }
        }
    }
    fn settle() {
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            match refresh_pending() {
                Ok(()) => break,
                Err(_) => {
                    assert!(Instant::now() < until, "Owned cleanup did not finish");
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        assert!(!BUSY.load(Ordering::Acquire));
    }
    /// Reads the real screen into memory and discards it; opens no window.
    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "release measurement of the built program named by SHOTLET_NATIVE_BENCH_BINARY"]
    fn windows_capture_latency() -> Result<()> {
        let _serial = lock(&SERIAL);
        let binary = std::env::var_os("SHOTLET_NATIVE_BENCH_BINARY")
            .context("Missing benchmark executable")?;
        let command = |argument: &str| {
            let mut command = Command::new(&binary);
            command
                .arg(argument)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            command
        };
        let run = |call: NativeCaptureCall, operation| -> Result<(NativeCaptureReply, f64)> {
            let command = command(CHILD_ARGUMENT);
            let started = Instant::now();
            let timeout = Duration::from_secs(20);
            let reply =
                execute_operation(move || Ok(command), call, &|| Ok(()), timeout, operation)?;
            Ok((reply, started.elapsed().as_secs_f64() * 1000.0))
        };
        let (NativeCaptureReply::Displays(displays), _) =
            run(NativeCaptureCall::Displays, Operation::Still)?
        else {
            anyhow::bail!("Expected displays");
        };
        let display = displays
            .iter()
            .find(|display| display.is_primary)
            .context("Missing primary display")?;
        let request = NativeCaptureCall::Batch {
            requests: vec![app_core::CaptureRequest::Display(display.id.clone())],
            options: Default::default(),
        };
        let mut samples = [const { Vec::new() }; 3];
        for _ in 0..105 {
            samples[0].push(run(NativeCaptureCall::Displays, Operation::Still)?.1);
            samples[1].push(run(request.clone(), Operation::Still)?.1);
            let standby = start_standby(command(STANDBY_ARGUMENT))?;
            // The measured time the graphics need to attach after the shortcut.
            std::thread::sleep(Duration::from_millis(25));
            samples[2].push(run(request.clone(), Operation::Prepared(Box::new(standby)))?.1);
        }
        let mut report = serde_json::json!({"width": display.width, "height": display.height});
        for (name, values) in ["displays", "capture", "prepared_capture"].iter().zip(&mut samples) {
            let values = &mut values[5..];
            values.sort_by(f64::total_cmp);
            report[name] = serde_json::json!({"p50_ms": values[49], "p95_ms": values[94], "max_ms": values[99]});
        }
        println!("{report}");
        Ok(())
    }
    #[test]
    fn descriptor_probe() -> Result<()> {
        if std::env::var_os("SHOTLET_NATIVE_DESCRIPTOR_PROBE").is_none() {
            return Ok(());
        }
        let value = std::env::var(transport::ENV)?;
        let fields = value.split(':').collect::<Vec<_>>();
        #[cfg(unix)]
        {
            let fd: i32 = fields[1].parse()?;
            let expected: u64 = std::env::var("SHOTLET_NATIVE_DESCRIPTOR_INODE")?.parse()?;
            let mut info: libc::stat = unsafe { std::mem::zeroed() };
            ensure!(
                unsafe { libc::fstat(fd, &mut info) } != 0 || info.st_ino as u64 != expected,
                "Private native socket survived exec"
            );
        }
        #[cfg(target_os = "windows")]
        {
            use windows_sys::Win32::{
                Storage::FileSystem::*, System::Pipes::GetNamedPipeServerProcessId,
            };
            let expected: u32 = fields[3].parse()?;
            for field in [fields[1], fields[2]] {
                let handle = field.parse::<usize>()? as windows_sys::Win32::Foundation::HANDLE;
                if unsafe { GetFileType(handle) } == FILE_TYPE_PIPE {
                    let mut owner = 0;
                    ensure!(
                        unsafe { GetNamedPipeServerProcessId(handle, &mut owner) } == 0
                            || owner != expected,
                        "Private native pipe survived exec"
                    );
                }
            }
        }
        Ok(())
    }
    #[test]
    fn owned_process_roundtrip_keeps_exact_pixels_and_releases_admission() {
        let _serial = lock(&SERIAL);
        settle();
        for _ in 0..3 {
            let reply = execute_command(
                fake_command("success", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5),
            )
            .unwrap();
            let NativeCaptureReply::Frames(frames) = reply else {
                panic!("not frames");
            };
            assert_eq!(frames[0].pixels.as_raw(), frame().pixels.as_raw());
            settle();
        }
    }
    #[test]
    fn malformed_or_truncated_owned_worker_never_returns_an_image_group() {
        let _serial = lock(&SERIAL);
        settle();
        for mode in ["malformed", "truncated"] {
            assert!(
                execute_command(
                    fake_command(mode, None),
                    call(),
                    &|| Ok(()),
                    Duration::from_secs(5)
                )
                .is_err()
            );
            settle();
        }
    }
    #[test]
    fn inherited_native_channel_is_closed_before_any_grandchild_exec() {
        let _serial = lock(&SERIAL);
        settle();
        assert!(
            execute_command(
                fake_command("descriptor", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5)
            )
            .is_ok()
        );
        settle();
    }
    #[cfg(unix)]
    #[test]
    fn cancellation_ends_the_owned_process_group_including_its_descendant() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("pid");
        let result = execute_command(
            fake_command("descendant", Some(&marker)),
            call(),
            &|| Ok(()),
            Duration::from_secs(1),
        );
        assert!(result.is_err());
        let descendant: i32 = std::fs::read_to_string(marker.with_extension("descendant"))
            .unwrap()
            .parse()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while process_live(descendant) {
            assert!(
                Instant::now() < until,
                "Owned descendant escaped cancellation"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        settle();
    }
    #[cfg(unix)]
    #[test]
    fn normal_root_exit_kills_its_live_descendant_before_reaping_and_releases_admission() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("root");
        let result = execute_command(
            fake_command("exit_descendant", Some(&marker)),
            call(),
            &|| Ok(()),
            Duration::from_secs(5),
        );
        let descendant: i32 = std::fs::read_to_string(marker.with_extension("descendant"))
            .unwrap()
            .parse()
            .unwrap();
        let alive = process_live(descendant);
        if alive {
            unsafe {
                libc::kill(descendant, libc::SIGKILL);
            }
        }
        assert!(!alive, "A normal root exit left its descendant running");
        assert!(result.is_ok());
        settle();
        assert!(
            execute_command(
                fake_command("success", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5)
            )
            .is_ok()
        );
        settle();
    }
    #[cfg(unix)]
    #[test]
    fn reaped_job_never_signals_a_reused_numeric_group_identifier() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("victim");
        let saved = marker.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let canceled = stop.clone();
        let victim = std::thread::spawn(move || {
            execute_command(
                fake_command("hang", Some(&saved)),
                call(),
                &|| {
                    if canceled.load(Ordering::Acquire) {
                        Err(CaptureError::NativeCanceled)
                    } else {
                        Ok(())
                    }
                },
                Duration::from_secs(5),
            )
        });
        let until = Instant::now() + Duration::from_secs(5);
        let pid: i32 = loop {
            if let Ok(pid) = std::fs::read_to_string(&marker).unwrap_or_default().parse() {
                break pid;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        };
        let mut already_exited = Command::new(std::env::current_exe().unwrap())
            .arg("--list")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        assert!(already_exited.wait().unwrap().success());
        let mut retired = Job {
            child: already_exited,
            group: pid,
            completion: None,
            live_members: None,
            status: Some(true),
        };
        retired.stop();
        let alive = process_live(pid);
        stop.store(true, Ordering::Release);
        assert!(
            alive,
            "A retired job signaled another live group's numeric identifier"
        );
        assert!(victim.join().unwrap().is_err());
        settle();
    }
    #[test]
    fn stalled_owned_process_times_out_and_cancellation_terminates_it_without_replacement() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("pid");
        let started = Instant::now();
        let result = execute_command(
            fake_command("hang", Some(&marker)),
            call(),
            &|| Ok(()),
            Duration::from_secs(1),
        );
        assert!(matches!(
            result,
            Err(CaptureError::NativeTimeout | CaptureError::NativeCleanupPending)
        ));
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(marker.exists());
        settle();
        let started = Instant::now();
        let result = execute_command(
            fake_command("hang", Some(&marker)),
            call(),
            &|| {
                if started.elapsed() >= Duration::from_millis(250) {
                    Err(CaptureError::NativeCanceled)
                } else {
                    Ok(())
                }
            },
            Duration::from_secs(5),
        );
        assert!(matches!(
            result,
            Err(CaptureError::NativeCanceled | CaptureError::NativeCleanupPending)
        ));
        assert!(started.elapsed() < Duration::from_secs(3));
        settle();
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn windows_sent_message_flood_is_contained_by_parent_deadline() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("pid");
        let started = Instant::now();
        let result = execute_command(
            fake_command("sent_flood", Some(&marker)),
            call(),
            &|| Ok(()),
            Duration::from_secs(2),
        );
        assert!(matches!(
            result,
            Err(CaptureError::NativeTimeout | CaptureError::NativeCleanupPending)
        ));
        assert!(started.elapsed() < Duration::from_secs(4));
        let handled = std::fs::read_to_string(marker.with_extension("messages"))
            .unwrap()
            .parse::<usize>()
            .unwrap();
        assert!(
            handled >= 128,
            "Fixture must dispatch real nonqueued messages before timeout"
        );
        settle();
    }
    #[test]
    fn active_native_job_refuses_concurrent_admission_without_a_backlog() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("ready");
        let worker_marker = marker.clone();
        let running = std::thread::spawn(move || {
            execute_command(
                fake_command("slow", Some(&worker_marker)),
                call(),
                &|| Ok(()),
                Duration::from_secs(5),
            )
        });
        let until = Instant::now() + Duration::from_secs(5);
        while !marker.exists() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(
            execute_command(
                fake_command("success", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5)
            ),
            Err(CaptureError::NativeBusy)
        ));
        assert!(running.join().unwrap().is_ok());
        settle();
    }
    #[test]
    fn coalesced_inventory_keeps_independent_success_and_failure_results() {
        let _serial = lock(&SERIAL);
        settle();
        let reply = execute_command(
            fake_command("inventory", None),
            NativeCaptureCall::Inventory,
            &|| Ok(()),
            Duration::from_secs(5),
        )
        .unwrap();
        let NativeCaptureReply::Inventory(inventory) = reply else {
            panic!("not inventory");
        };
        assert_eq!(inventory.displays.unwrap()[0].id, "fixture");
        assert!(matches!(
            inventory.windows,
            Err(CaptureError::Unsupported(_))
        ));
        settle();
    }
    #[test]
    fn one_capture_contender_cancels_enumeration_without_queuing_a_second_capture() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let enumeration_marker = folder.0.join("enum");
        let em = enumeration_marker.clone();
        let enumeration = std::thread::spawn(move || {
            execute_command(
                fake_command("hang", Some(&em)),
                NativeCaptureCall::Displays,
                &|| Ok(()),
                Duration::from_secs(5),
            )
        });
        let until = Instant::now() + Duration::from_secs(5);
        while !enumeration_marker.exists() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(2));
        }
        let capture_marker = folder.0.join("capture");
        let cm = capture_marker.clone();
        let capture = std::thread::spawn(move || {
            execute_command(
                fake_command("slow", Some(&cm)),
                call(),
                &|| Ok(()),
                Duration::from_secs(5),
            )
        });
        while !HANDOFF.load(Ordering::Acquire) && !capture_marker.exists() {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(matches!(
            execute_command(
                fake_command("success", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5)
            ),
            Err(CaptureError::NativeBusy)
        ));
        assert!(matches!(
            enumeration.join().unwrap(),
            Err(CaptureError::NativeCanceled)
        ));
        assert!(capture.join().unwrap().is_ok());
        settle();
    }
    #[test]
    fn released_admission_remains_reserved_until_the_handoff_owner_claims_it() {
        let _serial = lock(&SERIAL);
        settle();
        let enumeration_cancel = Arc::new(AtomicBool::new(false));
        let enumeration = admit(
            &NativeCaptureCall::Displays,
            enumeration_cancel.clone(),
            &|| Ok(()),
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap();
        let (paused, at_handoff) = mpsc::sync_channel(1);
        let (resume, resumed) = mpsc::sync_channel(1);
        let (claimed, owner_claimed) = mpsc::sync_channel(1);
        let (finish, finishing) = mpsc::sync_channel(1);
        let owner = std::thread::spawn(move || {
            let once = AtomicBool::new(false);
            let admission = admit(
                &call(),
                Arc::new(AtomicBool::new(false)),
                &|| {
                    // Pause before the release: afterwards the owner may claim without another check.
                    if !once.swap(true, Ordering::AcqRel) {
                        paused.send(()).unwrap();
                        resumed.recv_timeout(Duration::from_secs(5)).unwrap();
                    }
                    Ok(())
                },
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap();
            claimed.send(()).unwrap();
            finishing.recv_timeout(Duration::from_secs(5)).unwrap();
            drop(admission);
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        at_handoff.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(BUSY.load(Ordering::Acquire) && HANDOFF.load(Ordering::Acquire));
        assert!(enumeration_cancel.load(Ordering::Acquire));
        drop(enumeration);
        assert!(!BUSY.load(Ordering::Acquire) && HANDOFF.load(Ordering::Acquire));
        for contender in [NativeCaptureCall::Displays, call()] {
            assert!(matches!(
                admit(
                    &contender,
                    Arc::new(AtomicBool::new(false)),
                    &|| Ok(()),
                    deadline
                ),
                Err(CaptureError::NativeBusy)
            ));
        }
        assert!(!BUSY.load(Ordering::Acquire));
        resume.send(()).unwrap();
        owner_claimed.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            BUSY.load(Ordering::Acquire)
                && lock(&ACTIVE).as_ref().unwrap().priority == AdmissionPriority::Capture
        );
        finish.send(()).unwrap();
        owner.join().unwrap();
        settle();
    }
    #[test]
    fn owned_pending_reaper_retains_admission_until_confirmed_finished() {
        let _serial = lock(&SERIAL);
        settle();
        BUSY.store(true, Ordering::Release);
        let (stop, waiting) = mpsc::sync_channel(1);
        let thread = std::thread::spawn(move || {
            let _ = waiting.recv();
        });
        *lock(&PENDING) = Some(Pending {
            thread,
            job: Arc::new(Mutex::new(None)),
            _admission: Admission,
        });
        assert!(matches!(
            execute_command(
                fake_command("success", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5)
            ),
            Err(CaptureError::NativeCleanupPending)
        ));
        assert!(BUSY.load(Ordering::Acquire));
        stop.send(()).unwrap();
        settle();
    }
    #[test]
    fn blocked_owned_startup_returns_pending_and_never_launches_after_its_deadline() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("must-not-run");
        let saved = marker.clone();
        let (ready, received) = mpsc::sync_channel(1);
        let (release, blocked) = mpsc::sync_channel(1);
        let caller = std::thread::spawn(move || {
            execute_factory(
                move || {
                    ready.send(()).unwrap();
                    let _ = blocked.recv();
                    Ok(fake_command("success", Some(&saved)))
                },
                call(),
                &|| Ok(()),
                Duration::from_millis(100),
            )
        });
        received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(matches!(
            caller.join().unwrap(),
            Err(CaptureError::NativeCleanupPending)
        ));
        assert!(BUSY.load(Ordering::Acquire));
        assert!(matches!(
            execute_command(
                fake_command("success", None),
                call(),
                &|| Ok(()),
                Duration::from_secs(5)
            ),
            Err(CaptureError::NativeCleanupPending)
        ));
        release.send(()).unwrap();
        settle();
        assert!(!marker.exists());
    }
    #[test]
    fn owner_fixture() -> Result<()> {
        if std::env::var_os("SHOTLET_CAPTURE_OWNER_FIXTURE").is_none() {
            return Ok(());
        }
        let marker = std::env::var_os(MARKER).context("Missing owned PID marker")?;
        let mode =
            std::env::var("SHOTLET_CAPTURE_OWNER_MODE").unwrap_or_else(|_| "hang".into());
        #[cfg(unix)]
        if mode == "video_owner_encode" || mode == "video_owner_probe" {
            let output = Path::new(&marker).with_extension("raw");
            if mode == "video_owner_probe" {
                std::fs::write(output.with_extension("hold-probe"), b"private probe pause")?;
            }
            let plan = video_plan(output);
            let call = plan.call.clone();
            let marker = PathBuf::from(marker);
            let _ = execute_operation(
                move || {
                    Ok(fake_command(
                        if mode == "video_owner_encode" {
                            "video_hang"
                        } else {
                            "video"
                        },
                        Some(&marker),
                    ))
                },
                call,
                &|| Ok(()),
                Duration::from_secs(20),
                Operation::Video(Box::new(plan)),
            );
            return Ok(());
        }
        let _ = execute_command(
            fake_command(&mode, Some(Path::new(&marker))),
            call(),
            &|| Ok(()),
            Duration::from_secs(20),
        );
        Ok(())
    }
    #[cfg(unix)]
    fn process_details(pid: i32) -> String {
        #[cfg(target_os = "macos")]
        {
            format!("{:?}", unix::process_state(pid))
        }
        #[cfg(target_os = "linux")]
        {
            format!("pid={pid} live={}", process_live(pid))
        }
    }
    #[cfg(unix)]
    fn process_live(pid: i32) -> bool {
        #[cfg(target_os = "linux")]
        {
            if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
                return stat
                    .rsplit(')')
                    .next()
                    .is_some_and(|fields| !fields.trim_start().starts_with('Z'));
            }
            false
        }
        #[cfg(target_os = "macos")]
        {
            unix::process_live(pid)
        }
    }
    #[cfg(target_os = "windows")]
    fn process_live(pid: i32) -> bool {
        use windows_sys::Win32::{Foundation::*, System::Threading::*};
        let handle = unsafe {
            OpenProcess(
                PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid as u32,
            )
        };
        if handle.is_null() {
            return false;
        }
        let live = unsafe { WaitForSingleObject(handle, 0) } == WAIT_TIMEOUT;
        unsafe {
            CloseHandle(handle);
        }
        live
    }
    #[test]
    fn parent_death_ends_the_native_child_without_user_session_access() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("pid");
        let mut owner = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "capture_worker::tests::owner_fixture",
                "--nocapture",
            ])
            .env("SHOTLET_CAPTURE_OWNER_FIXTURE", "1")
            .env(MARKER, &marker)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !marker.exists() {
            if Instant::now() >= until {
                let _ = owner.kill();
                let _ = owner.wait();
                panic!("Owned child did not start");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let pid: i32 = loop {
            if let Ok(pid) = std::fs::read_to_string(&marker).unwrap_or_default().parse() {
                break pid;
            }
            if Instant::now() >= until {
                let _ = owner.kill();
                let _ = owner.wait();
                panic!("Owned PID marker was not completed");
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        assert!(process_live(pid));
        owner.kill().unwrap();
        owner.wait().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while process_live(pid) {
            assert!(Instant::now() < until, "Native child escaped its parent");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[cfg(unix)]
    #[test]
    fn video_parent_loss_stops_source_encoder_and_probe_without_a_global_pid_signal() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        for (mode, extension) in [
            ("video_owner_encode", "peer"),
            ("video_owner_probe", "probe"),
        ] {
            let marker = folder.0.join(mode);
            let peer_marker = marker.with_extension(extension);
            let mut owner = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "capture_worker::tests::owner_fixture",
                    "--nocapture",
                ])
                .env("SHOTLET_CAPTURE_OWNER_FIXTURE", "1")
                .env("SHOTLET_CAPTURE_OWNER_MODE", mode)
                .env(MARKER, &marker)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            let mut read_pid = |path: &Path| loop {
                if let Ok(pid) = std::fs::read_to_string(path)
                    .unwrap_or_default()
                    .parse::<i32>()
                {
                    break pid;
                }
                if Instant::now() >= until {
                    let _ = owner.kill();
                    let _ = owner.wait();
                    panic!("Video owned fixture did not start");
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let source = read_pid(&marker);
            let peer = read_pid(&peer_marker);
            assert!(source > 1 && peer > 1);
            let source_initial = process_details(source);
            let peer_initial = process_details(peer);
            eprintln!(
                "Owned video ready mode={mode} owner={} source={source_initial} peer={peer_initial}",
                owner.id()
            );
            assert!(process_live(source) && process_live(peer));
            owner.kill().unwrap();
            owner.wait().unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let source_live = process_live(source);
                let peer_live = process_live(peer);
                if !source_live && !peer_live {
                    break;
                }
                assert!(
                    Instant::now() < until,
                    "Owned video family survived parent loss: mode={mode} source_initial={source_initial} peer_initial={peer_initial} source_final={} peer_final={}",
                    process_details(source),
                    process_details(peer)
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
    #[cfg(unix)]
    #[test]
    fn parent_death_terminates_the_workers_live_process_group() {
        let _serial = lock(&SERIAL);
        settle();
        let folder = Folder::new();
        let marker = folder.0.join("pid");
        let descendant_marker = marker.with_extension("descendant");
        let mut owner = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "capture_worker::tests::owner_fixture",
                "--nocapture",
            ])
            .env("SHOTLET_CAPTURE_OWNER_FIXTURE", "1")
            .env("SHOTLET_CAPTURE_OWNER_MODE", "descendant")
            .env(MARKER, &marker)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let mut read_pid = |path: &Path| loop {
            if let Ok(pid) = std::fs::read_to_string(path)
                .unwrap_or_default()
                .parse::<i32>()
            {
                break pid;
            }
            if Instant::now() >= until {
                let _ = owner.kill();
                let _ = owner.wait();
                panic!("Owned process group did not start");
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let root = read_pid(&marker);
        let descendant = read_pid(&descendant_marker);
        assert!(process_live(root) && process_live(descendant));
        owner.kill().unwrap();
        owner.wait().unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while process_live(root) || process_live(descendant) {
            assert!(Instant::now() < until, "Native family escaped its parent");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "explicit optimized private-Xvfb 4K timing/RSS comparison; never use a user display"]
    fn native_worker_4k_comparison() -> Result<()> {
        use app_core::CaptureBackend;
        let _serial = lock(&SERIAL);
        settle();
        ensure!(
            !cfg!(debug_assertions),
            "This measurement requires the optimized profile"
        );
        ensure!(
            std::env::var("SHOTLET_NATIVE_BENCH_PRIVATE").as_deref() == Ok("1"),
            "Private fixture opt-in is required"
        );
        let mode = std::env::var("SHOTLET_NATIVE_BENCH_MODE")?;
        ensure!(
            matches!(mode.as_str(), "inline" | "worker"),
            "Invalid benchmark mode"
        );
        let display = std::env::var("SHOTLET_NATIVE_BENCH_DISPLAY")?;
        let binary = std::env::var_os("SHOTLET_NATIVE_BENCH_BINARY")
            .context("Missing benchmark executable")?;
        let backend = app_core::XcapBackend::new(PathBuf::new());
        let request = NativeCaptureCall::Batch {
            requests: vec![app_core::CaptureRequest::Display(display.clone())],
            options: Default::default(),
        };
        let capture = || -> Result<app_core::CapturedImage> {
            if mode == "inline" {
                return Ok(backend.capture_display(&display)?);
            }
            let mut command = Command::new(&binary);
            command
                .arg(CHILD_ARGUMENT)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .env_remove(crate::task_clipboard::ENV);
            let NativeCaptureReply::Frames(mut frames) = execute_command(
                command,
                request.clone(),
                &|| Ok(()),
                Duration::from_secs(20),
            )?
            else {
                anyhow::bail!("Expected benchmark frame");
            };
            frames.pop().context("Missing benchmark frame")
        };
        let validate = |frame: &app_core::CapturedImage| -> Result<()> {
            ensure!(
                frame.pixels.dimensions() == (3840, 2160),
                "Benchmark source must be the private 3840×2160 output"
            );
            ensure!(
                frame
                    .pixels
                    .pixels()
                    .all(|pixel| pixel.0 == [17, 29, 71, 255]),
                "Private benchmark pixels changed"
            );
            Ok(())
        };
        for _ in 0..5 {
            validate(&capture()?)?;
        }
        let descriptors_before = std::fs::read_dir("/proc/self/fd")?.count();
        let usage = |children| -> Result<libc::rusage> {
            let mut usage = unsafe { std::mem::zeroed() };
            ensure!(
                unsafe {
                    libc::getrusage(
                        if children {
                            libc::RUSAGE_CHILDREN
                        } else {
                            libc::RUSAGE_SELF
                        },
                        &mut usage,
                    )
                } == 0,
                "Cannot read benchmark resource usage"
            );
            Ok(usage)
        };
        let baseline = usage(false)?;
        let baseline_children = usage(true)?;
        let mut times = Vec::with_capacity(100);
        for _ in 0..100 {
            let started = Instant::now();
            let frame = capture()?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
            validate(&frame)?;
            drop(frame);
        }
        settle();
        let process = usage(false)?;
        let children = usage(true)?;
        let cpu = |value: &libc::rusage| {
            (value.ru_utime.tv_sec + value.ru_stime.tv_sec) as f64 * 1000.0
                + (value.ru_utime.tv_usec + value.ru_stime.tv_usec) as f64 / 1000.0
        };
        let mut sorted = times.clone();
        sorted.sort_by(f64::total_cmp);
        let descriptors_after = std::fs::read_dir("/proc/self/fd")?.count();
        ensure!(
            descriptors_after == descriptors_before && !BUSY.load(Ordering::Acquire),
            "Benchmark retained descriptors or an active native owner"
        );
        println!(
            "{}",
            serde_json::json!({"mode":mode,"samples":times.len(),"warmups":5,"width":3840,"height":2160,
            "rgba_bytes":3840u64*2160*4,"p50_ms":sorted[49],"p95_ms":sorted[94],"max_ms":sorted[99],"samples_ms":times,
            "parent_reported_peak_rss_kib":process.ru_maxrss,"largest_child_reported_peak_rss_kib":children.ru_maxrss,
            "parent_cpu_ms":cpu(&process)-cpu(&baseline),"children_cpu_ms":cpu(&children)-cpu(&baseline_children),
            "parent_context_switches":process.ru_nvcsw+process.ru_nivcsw-baseline.ru_nvcsw-baseline.ru_nivcsw,
            "children_context_switches":children.ru_nvcsw+children.ru_nivcsw-baseline_children.ru_nvcsw-baseline_children.ru_nivcsw,
            "descriptors_before":descriptors_before,"descriptors_after":descriptors_after,"pending_owner":false,"exact_generated_pixels":true})
        );
        Ok(())
    }
}

#[cfg(all(test, feature = "native-drop-probe", target_os = "linux"))]
mod native_drop_probe_tests {
    use super::*;
    fn executor(
        call: NativeCaptureCall,
        check: &NativeCaptureCheck<'_>,
        _: app_core::NativeCaptureContext,
    ) -> std::result::Result<NativeCaptureReply, CaptureError> {
        let binary = std::env::var_os("SHOTLET_NATIVE_DROP_BINARY")
            .ok_or_else(|| CaptureError::Backend("Missing owned native drop binary".into()))?;
        let mut command = Command::new(binary);
        command
            .arg(CHILD_ARGUMENT)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // Positive transfers must use the descriptor's captured display, not this decoy.
        command.env(
            "DISPLAY",
            std::env::var_os("SHOTLET_NATIVE_DROP_DECOY_DISPLAY")
                .ok_or_else(|| CaptureError::Backend("Missing private decoy display".into()))?,
        );
        let timeout = operation_timeout(&call);
        execute_command(command, call, check, timeout)
    }
    #[test]
    #[ignore = "real GPUI X11→owned Xdnd source→production isolated worker; requires an owned drop source on a private X server"]
    fn native_x11_drop_end_to_end() {
        assert_eq!(
            std::env::var("SHOTLET_NATIVE_DROP_PRIVATE").as_deref(),
            Ok("1")
        );
        app_core::install_native_capture_executor(executor).unwrap();
        app_ui::install_unix_native_drop_reader().unwrap();
        app_ui::run_native_x11_drop_probe();
    }
}

#[cfg(all(test, feature = "native-drop-probe", target_os = "macos"))]
mod native_mac_drop_probe_tests {
    use super::*;
    use std::{io::Read, os::fd::AsRawFd};
    struct Provider(std::process::Child);
    impl Drop for Provider {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    #[test]
    #[ignore = "private named pasteboard and actual isolated native worker; explicit owned macOS fixture only"]
    fn native_mac_drop_worker_from_owned_pasteboard() -> Result<()> {
        ensure!(
            std::env::var("SHOTLET_NATIVE_DROP_PRIVATE").as_deref() == Ok("1"),
            "Private opt-in required"
        );
        let provider = std::env::var_os("SHOTLET_NATIVE_DROP_PROVIDER")
            .context("Missing owned provider executable")?;
        let binary = std::env::var_os("SHOTLET_NATIVE_DROP_BINARY")
            .context("Missing production native worker executable")?;
        for mode in ["direct", "file", "uri", "stall", "over-limit", "change"] {
            let mut child = Provider(
                Command::new(&provider)
                    .arg(mode)
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn()?,
            );
            let output = child
                .0
                .stdout
                .take()
                .context("Owned provider descriptor stream missing")?;
            let mut output = output;
            let fd = output.as_raw_fd();
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            ensure!(
                flags >= 0
                    && unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } >= 0,
                "Cannot bound owned provider descriptor read"
            );
            let mut descriptor = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(5);
            while descriptor.last() != Some(&b'\n') {
                ensure!(
                    descriptor.len() < 1024 && Instant::now() < deadline,
                    "Owned provider descriptor exceeds byte/time bound"
                );
                let mut poll = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                let timeout = deadline
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(i32::MAX as u128) as i32;
                ensure!(
                    unsafe { libc::poll(&mut poll, 1, timeout) } > 0,
                    "Owned provider descriptor timed out"
                );
                let mut byte = [0];
                match output.read(&mut byte) {
                    Ok(1) => descriptor.push(byte[0]),
                    Err(error)
                        if matches!(
                            error.kind(),
                            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
                        ) => {}
                    _ => anyhow::bail!("Owned provider descriptor closed"),
                }
            }
            let value: serde_json::Value = serde_json::from_slice(&descriptor)?;
            let source = app_core::NativeDropSource::MacPasteboard {
                name: value["name"]
                    .as_str()
                    .context("Missing private pasteboard name")?
                    .to_owned(),
                change_count: value["change_count"]
                    .as_i64()
                    .context("Missing private ownership count")?,
            };
            source.validate()?;
            let run = |image| {
                let mut command = Command::new(&binary);
                command
                    .arg(CHILD_ARGUMENT)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                execute_command(
                    command,
                    NativeCaptureCall::NativeDrop {
                        source: source.clone(),
                        image,
                    },
                    &|| Ok(()),
                    Duration::from_secs(5),
                )
            };
            let NativeCaptureReply::NativeDrop(probe) = run(false)? else {
                anyhow::bail!("Wrong native probe kind");
            };
            if mode == "file" {
                ensure!(
                    probe.mime == app_core::NativeDropMime::UriList
                        && probe.bytes == b"file:///private/fixture-%FF.png\r\n",
                    "Native file reference bytes changed"
                );
                continue;
            }
            if mode == "uri" {
                ensure!(
                    probe.mime == app_core::NativeDropMime::UriList
                        && probe.bytes == b"https://example.invalid/image.png?private-query-token",
                    "Native URL bytes changed"
                );
                continue;
            }
            ensure!(
                probe.mime == app_core::NativeDropMime::Png && probe.bytes.is_empty(),
                "Hover acquired a raster body"
            );
            let started = Instant::now();
            match (mode, run(true)) {
                ("direct", Ok(NativeCaptureReply::NativeDrop(reply))) => {
                    ensure!(
                        reply.mime == app_core::NativeDropMime::Png && !reply.bytes.is_empty(),
                        "Native encoded image absent"
                    );
                    let pixels = image::load_from_memory(&reply.bytes)?.to_rgba8();
                    ensure!(
                        pixels.dimensions() == (2, 1)
                            && pixels.as_raw() == &[11, 23, 37, 255, 43, 59, 71, 128],
                        "Private native raster pixels differ"
                    );
                }
                ("stall" | "over-limit" | "change", Err(_)) => {}
                _ => anyhow::bail!("Native promised-data refusal/positive oracle failed"),
            }
            ensure!(
                started.elapsed() < Duration::from_secs(7),
                "Native provider exceeded its owned deadline"
            );
            drop(child);
        }
        Ok(())
    }
}
