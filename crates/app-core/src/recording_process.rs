//! Records a video in a process of its own. Graphics drivers and encoders keep memory for as long
//! as their process lives; this way all of it is free again after the recording.
//! The two processes only talk over the pipes of the child, and it ends when they close.

use crate::{
    screen_area::ScreenArea,
    screen_recording::{EARLY, RecordingControl, RecordingOptions, record_here},
};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};

const WORKER: &str = "__recording-worker";
/// Finishing a long video takes a moment, but never this long.
const LONGEST_END: Duration = Duration::from_secs(60);
static INSTALLED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize)]
struct Job {
    area: ScreenArea,
    options: RecordingOptions,
    path: PathBuf,
}

#[derive(Serialize, Deserialize)]
enum Report {
    /// Milliseconds since the first picture.
    Recorded(u64),
    /// Something for the log.
    Note(String),
    Done(u64),
    Failed(String),
}

/// Says that this program answers to the argument of the child. Tests and other programs do not
/// and record in their own process.
pub fn install_recording_process() {
    INSTALLED.store(true, Ordering::Relaxed);
}

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        // Has ended already unless something went wrong.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(job: &Job) -> Result<Running> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Running(
        Command::new(std::env::current_exe()?)
            .arg(WORKER)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?,
    );
    let mut line = serde_json::to_vec(job)?;
    line.push(b'\n');
    child.0.stdin.as_mut().context("no pipe")?.write_all(&line)?;
    Ok(child)
}

/// `None` when no other process could do it and nothing is recorded yet.
pub(crate) fn record(
    area: ScreenArea,
    options: RecordingOptions,
    path: &Path,
    control: &RecordingControl,
) -> Result<Option<Duration>> {
    if !INSTALLED.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let job = Job { area, options, path: path.to_owned() };
    let mut child = match start(&job) {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "the recording runs in the process of the app");
            return Ok(None);
        }
    };
    let mut input = child.0.stdin.take().context("The recording cannot be controlled")?;
    let output = child.0.stdout.take().context("The recording cannot be controlled")?;
    let (send, reports) = channel();
    // Ends with the pipe of the child.
    std::thread::Builder::new().name("recording-reports".into()).spawn(move || {
        for line in BufReader::new(output.take(16 * 1024 * 1024)).lines() {
            let Some(report) = line.ok().and_then(|line| serde_json::from_str(&line).ok()) else {
                break;
            };
            if send.send(report).is_err() {
                break;
            }
        }
    })?;
    let (mut paused, mut ending) = (false, None);
    loop {
        match reports.recv_timeout(Duration::from_millis(30)) {
            Ok(Report::Recorded(at)) => control.set_recorded(Duration::from_millis(at)),
            Ok(Report::Note(note)) => tracing::warn!(%note, "recording"),
            Ok(Report::Done(length)) => {
                // The file is closed when the process is gone.
                drop(input);
                let _ = child.0.wait();
                return Ok(Some(Duration::from_millis(length)));
            }
            Ok(Report::Failed(error)) => bail!(error),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                drop(child);
                if control.discarded() {
                    return Ok(Some(Duration::ZERO));
                }
                if control.recorded().is_none_or(|at| at < EARLY) && !control.ended() {
                    tracing::warn!("the recording process ended; recording in the app instead");
                    let _ = std::fs::remove_file(path);
                    return Ok(None);
                }
                bail!("The recording ended unexpectedly");
            }
        }
        if control.paused() != paused {
            paused = !paused;
            let _ = input.write_all(if paused { b"p" } else { b"r" });
        }
        let wanted = control.ended().then(|| if control.discarded() { b"d" } else { b"s" });
        if let Some(wanted) = wanted
            && ending.is_none_or(|(sent, _)| sent != wanted)
        {
            let _ = input.write_all(wanted);
            ending = Some((wanted, Instant::now()));
        }
        if ending.is_some_and(|(_, since)| since.elapsed() > LONGEST_END) {
            bail!("The video could not be finished");
        }
    }
}

fn say(report: &Report) {
    let mut output = std::io::stdout().lock();
    // Without a reader the closed input ends the recording.
    let _ = serde_json::to_writer(&mut output, report);
    let _ = output.write_all(b"\n");
    let _ = output.flush();
}

/// The other side. Returns `false` when this process was started for something else.
pub fn try_recording_child(arguments: &[OsString]) -> Result<bool> {
    if !matches!(arguments, [only] if only == WORKER) {
        return Ok(false);
    }
    let mut input = BufReader::new(std::io::stdin());
    let mut line = String::new();
    input.by_ref().take(256 * 1024).read_line(&mut line)?;
    let job: Job = serde_json::from_str(&line)?;
    let control = RecordingControl::default();
    let commands = control.clone();
    std::thread::Builder::new().name("recording-commands".into()).spawn(move || {
        for command in input.bytes() {
            match command {
                Ok(b'p') => commands.pause(true),
                Ok(b'r') => commands.pause(false),
                Ok(b's') => commands.stop(),
                _ => break,
            }
        }
        // Discarded, or the app is gone.
        commands.discard();
    })?;
    let done = AtomicBool::new(false);
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            let mut last = None;
            while !done.load(Ordering::Relaxed) {
                if let Some(note) = control.take_note() {
                    say(&Report::Note(note));
                }
                let recorded = control.recorded();
                if recorded != last
                    && let Some(at) = recorded
                {
                    say(&Report::Recorded(at.as_millis() as u64));
                }
                last = recorded;
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let result = record_here(job.area, job.options, &job.path, &control);
        done.store(true, Ordering::Relaxed);
        result
    });
    if control.discarded() || result.is_err() {
        let _ = std::fs::remove_file(&job.path);
    }
    say(&match result {
        Ok(length) => Report::Done(length.as_millis() as u64),
        Err(error) => Report::Failed(format!("{error:#}")),
    });
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_argument_starts_a_recording_and_nothing_is_started_uninstalled() {
        assert!(!try_recording_child(&[]).unwrap());
        assert!(!try_recording_child(&["--open".into()]).unwrap());
        assert!(!try_recording_child(&[WORKER.into(), "x".into()]).unwrap());
        let area = ScreenArea { x: 0, y: 0, width: 64, height: 64 };
        let options = RecordingOptions::new(crate::RecordingFormat::Video);
        let control = RecordingControl::default();
        assert!(record(area, options, Path::new("missing.mp4"), &control).unwrap().is_none());
        let job = serde_json::to_string(&Job { area, options, path: "a.mp4".into() }).unwrap();
        assert!(!job.contains('\n') && serde_json::from_str::<Job>(&job).is_ok());
    }
}
