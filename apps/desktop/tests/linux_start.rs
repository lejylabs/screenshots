//! Starts the real program without a usable desktop. It must explain itself instead of crashing.
#![cfg(target_os = "linux")]
use std::{
    path::PathBuf,
    process::{Command, Output},
};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("screenshots-start-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("image.png"), "unused").unwrap();
        Self(path)
    }

    fn run(&self, displays: &[(&str, &str)]) -> Output {
        // An image window neither joins nor becomes the running app of this user.
        Command::new(env!("CARGO_BIN_EXE_screenshots"))
            .arg("--open")
            .arg(self.0.join("image.png"))
            .env_clear()
            // No notify-send: a test must not show anything.
            .env("PATH", "")
            .env("HOME", self.0.join("home"))
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("XDG_CONFIG_HOME", self.0.join("config"))
            .env("XDG_RUNTIME_DIR", &self.0)
            .envs(displays.iter().copied())
            .output()
            .unwrap()
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.0.join("data/screenshots/logs/start-error.log")).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).ok();
    }
}

#[test]
fn an_unreachable_desktop_is_reported_after_every_way_was_tried() {
    let fixture = Fixture::new();
    let output = fixture.run(&[("WAYLAND_DISPLAY", "missing-socket"), ("DISPLAY", ":65432")]);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("Trying again with X11"), "{stderr}");
    assert!(
        stderr.contains("Trying again with software graphics"),
        "{stderr}"
    );
    assert!(stderr.contains("Screenshots could not start"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
    let log = fixture.log();
    for line in [
        "start=normal",
        "trying=x11",
        "start=x11",
        "trying=software",
        "start=software",
    ] {
        assert!(
            log.lines().any(|found| found.starts_with(line)),
            "{line}: {log}"
        );
    }
    let directory = fixture.0.to_str().unwrap();
    assert!(
        !log.contains(directory) && !log.contains("missing-socket"),
        "{log}"
    );
}

#[test]
fn a_start_outside_a_desktop_says_so() {
    let fixture = Fixture::new();
    let output = fixture.run(&[]);
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains("needs a graphical desktop session"),
        "{stderr}"
    );
    assert!(fixture.log().contains("wayland=false x11=false"));
}
