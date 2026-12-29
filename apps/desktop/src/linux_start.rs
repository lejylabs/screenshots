//! Keeps a failed start on Linux from ending as a crash.
//!
//! GPUI and wgpu panic when the desktop or the graphics driver refuses the first window. Such a
//! start is repeated in this process by `exec`, first through X11, then with software graphics.
//! If nothing works, the reason goes to stderr, a notification and `logs/start-error.log`.
//! A start that succeeds pays for one panic hook and three environment lookups.
use std::{
    ffi::OsString,
    io::Write as _,
    os::unix::{
        fs::{DirBuilderExt as _, OpenOptionsExt as _},
        process::CommandExt as _,
    },
    path::{Path, PathBuf},
    process::Command,
};

/// Holds the step of a repeated start; absent in the first one.
const STEP: &str = "SCREENSHOTS_START_STEP";
const LOG: &str = "start-error.log";
const REASON_BYTES: usize = 600;
/// Hides every Vulkan driver from the loader, because this manifest does not exist.
const NO_VULKAN: &str = "/nonexistent/no-vulkan.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Normal,
    X11,
    Software,
}

impl Step {
    fn from_environment() -> Self {
        match std::env::var(STEP).as_deref() {
            Ok("x11") => Self::X11,
            Ok("software") => Self::Software,
            _ => Self::Normal,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::X11 => "x11",
            Self::Software => "software",
        }
    }
}

/// The display servers this start may use.
#[derive(Clone, Copy, Debug)]
struct Displays {
    wayland: bool,
    x11: bool,
    /// The starter handed over one Wayland connection. It is used up by the first attempt, and
    /// it must never be replaced by another display server (docs/linux-wayland-startup.md).
    inherited: bool,
}

impl Displays {
    fn detect() -> Self {
        let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        Self {
            wayland: set("WAYLAND_DISPLAY"),
            x11: set("DISPLAY"),
            inherited: std::env::var_os("WAYLAND_SOCKET").is_some(),
        }
    }
}

/// What to try after `step` failed.
fn next(step: Step, displays: Displays) -> Option<Step> {
    match step {
        _ if displays.inherited => None,
        Step::Normal if displays.wayland && displays.x11 => Some(Step::X11),
        Step::Normal | Step::X11 if displays.wayland || displays.x11 => Some(Step::Software),
        _ => None,
    }
}

fn prepare(command: &mut Command, step: Step) {
    command.env(STEP, step.name());
    match step {
        Step::Normal => {}
        Step::X11 => {
            // The session stays a Wayland session: captures keep asking the desktop portal.
            command
                .env_remove("WAYLAND_DISPLAY")
                .env("XDG_SESSION_TYPE", "wayland");
        }
        Step::Software => {
            command
                .env("LIBGL_ALWAYS_SOFTWARE", "1")
                .env("VK_DRIVER_FILES", NO_VULKAN)
                .env("VK_ICD_FILENAMES", NO_VULKAN);
        }
    }
}

/// Runs the desktop app; returns when it was closed normally.
pub(crate) fn run(desktop: impl FnOnce()) {
    let displays = Displays::detect();
    let step = Step::from_environment();
    // The resource probes also measure starts without a display.
    let probe =
        std::env::args_os().any(|arg| arg.as_encoded_bytes().starts_with(b"--resource-probe"));
    if !probe && !displays.wayland && !displays.x11 && !displays.inherited {
        fail(step, displays, "WAYLAND_DISPLAY and DISPLAY are not set");
    }
    let main = std::thread::current().id();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let starting = std::thread::current().id() == main && !app_ui::start_finished();
        if !starting || std::env::var_os("RUST_BACKTRACE").is_some() {
            previous(info);
        }
        if starting {
            let text = info.payload_as_str().unwrap_or("unknown error");
            let place = info.location().map_or_else(String::new, |place| {
                let file = Path::new(place.file()).file_name().unwrap_or_default();
                format!(" ({}:{})", file.to_string_lossy(), place.line())
            });
            // Unwinding would drop GPUI after its display connection, which crashes in the driver.
            // The next start gets nothing from this one: every descriptor closes on `exec`.
            fail(step, displays, &format!("{text}{place}"));
        }
    }));
    desktop();
}

/// Repeats the start in the next way, or reports why the app cannot start.
fn fail(step: Step, displays: Displays, reason: &str) -> ! {
    crate::capture_worker::drain_owned_workers();
    crate::file_clipboard::drain_owned_workers();
    let reason = sanitize(reason, &private_values());
    let mut entry = format!("start={} reason={reason}\n", step.name());
    let mut following = next(step, displays);
    if let Some(following) = following {
        entry.push_str(&format!("trying={}\n", following.name()));
    }
    let log = write_log(step, &entry);
    if let Some(following) = following.take() {
        eprintln!(
            "screenshots: The {} start failed: {reason}\nscreenshots: Trying again with {}.",
            step.name(),
            match following {
                Step::X11 => "X11",
                _ => "software graphics",
            }
        );
        if let Ok(program) = std::env::current_exe() {
            let mut command = Command::new(program);
            command.args(std::env::args_os().skip(1));
            prepare(&mut command, following);
            let error = command.exec();
            eprintln!("screenshots: The app could not be started again: {error}");
        }
    }
    let advice = advice(&reason, displays, &vulkan_drivers());
    eprintln!("screenshots: Screenshots could not start. {advice}\nscreenshots: Reason: {reason}");
    if log.is_some() {
        eprintln!("screenshots: Details are in {LOG} in the logs folder of the app data.");
    }
    crate::desktop_integration::submit_notification("Screenshots could not start", &advice).ok();
    // Without exit handlers: they belong to drivers that may be in use on this stack.
    unsafe { libc::_exit(1) }
}

/// What the user can do about `reason`.
fn advice(reason: &str, displays: Displays, drivers: &[String]) -> String {
    if !displays.wayland && !displays.x11 && !displays.inherited {
        return "It needs a graphical desktop session with Wayland or X11.".into();
    }
    if ["GPU", "surface", "wgpu", "EGL"]
        .iter()
        .any(|word| reason.contains(word))
    {
        let found = if drivers.is_empty() {
            "none".into()
        } else {
            drivers.join(", ")
        };
        return format!(
            "No graphics driver could show a window. Installed Vulkan drivers: {found}. Install \
             the one for your graphics card: vulkan-radeon for AMD, vulkan-intel for Intel or \
             nvidia-utils for NVIDIA; on Debian and Ubuntu mesa-vulkan-drivers."
        );
    }
    if reason.contains("connect") {
        return "The desktop session could not be reached.".into();
    }
    "An unexpected error happened before the first window.".into()
}

/// Names of the Vulkan driver manifests, such as `radeon_icd.json`.
fn vulkan_drivers() -> Vec<String> {
    let mut names: Vec<_> = ["/usr/share/vulkan/icd.d", "/etc/vulkan/icd.d"]
        .iter()
        .filter_map(|directory| std::fs::read_dir(directory).ok())
        .flat_map(|entries| entries.flatten().take(32))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json"))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Values of this session that must not appear in a report, with what replaces them.
fn private_values() -> Vec<(String, &'static str)> {
    [
        ("HOME", "~"),
        ("XDG_RUNTIME_DIR", "<runtime>"),
        ("WAYLAND_DISPLAY", "<wayland>"),
        ("DISPLAY", "<x11>"),
        ("USER", "<user>"),
    ]
    .into_iter()
    .filter_map(|(name, replacement)| {
        let value = std::env::var_os(name).map(OsString::into_string)?.ok()?;
        (value.len() > 1).then_some((value, replacement))
    })
    .collect()
}

/// One line without the names and paths of this user.
fn sanitize(reason: &str, private: &[(String, &'static str)]) -> String {
    // `Debug` of an error appends its backtrace, whose paths belong to the build.
    let reason = reason.split("Stack backtrace:").next().unwrap_or_default();
    let mut reason = reason.to_owned();
    for (value, replacement) in private {
        reason = reason.replace(value.as_str(), replacement);
    }
    let mut line = String::new();
    for word in reason.split_whitespace() {
        let path = word.trim_start_matches(['"', '\'', '(', '`']);
        let system = ["/usr/", "/lib", "/dev/", "/etc/"];
        let private = path.starts_with('/') && !system.iter().any(|start| path.starts_with(start));
        let word = if private { "<path>" } else { word };
        if line.len() + word.len() >= REASON_BYTES {
            break;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.extend(word.chars().filter(|character| !character.is_control()));
    }
    line
}

/// The first step starts a new file, so it always describes one start.
fn write_log(step: Step, entry: &str) -> Option<()> {
    let database = app_core::history_database_path().ok()?;
    write_log_in(&database.parent()?.join("logs"), step, entry)
        .inspect_err(|error| eprintln!("screenshots: {LOG} could not be written: {error}"))
        .ok()
}

fn write_log_in(directory: &Path, step: Step, entry: &str) -> std::io::Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(directory)?;
    let path: PathBuf = directory.join(LOG);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(path)?;
    if step == Step::Normal {
        file.set_len(0)?;
        let displays = Displays::detect();
        writeln!(
            file,
            "version={} wayland={} x11={} vulkan_drivers={}",
            app_core::version(),
            displays.wayland || displays.inherited,
            displays.x11,
            vulkan_drivers().join(",")
        )?;
    }
    file.write_all(entry.as_bytes())
}

#[cfg(test)]
#[path = "linux_start_tests.rs"]
mod tests;
