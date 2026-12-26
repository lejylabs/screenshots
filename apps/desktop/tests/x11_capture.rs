//! Real CLI captures of independently drawn pixels on a private Xvfb per test.
//! They prove native X11 readback, not behavior on physical monitors.
#![cfg(target_os = "linux")]

mod support;
#[path = "support/x11.rs"]
mod x11;

use image::{Rgba, RgbaImage};
use serde_json::{Value, json};
use std::{
    path::Path,
    process::{Command, Output, Stdio},
    time::{Duration, Instant},
};
use support::{Fixture, read, success, text};
use x11::Display;
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xproto::{
            AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, WindowClass,
        },
    },
};

fn color(x: u32, y: u32) -> [u8; 4] {
    [
        (x * 17 + y * 3) as u8,
        (x * 5 + y * 11) as u8,
        (x * 7 + y * 19) as u8,
        255,
    ]
}
fn expected(x: u32, y: u32, width: u32, height: u32) -> RgbaImage {
    RgbaImage::from_fn(width, height, |column, row| Rgba(color(x + column, y + row)))
}
#[track_caller]
fn pixels(path: &Path) -> RgbaImage {
    image::open(path).unwrap().into_rgba8()
}
#[track_caller]
fn refused(output: &Output) {
    assert!(!output.status.success() && output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}
fn displays(display: &Display, f: &Fixture) -> Value {
    let output = display.command(f).args(["list", "displays"]).output();
    success(output.unwrap()).remove(0)
}

#[test]
#[ignore = "starts a private Xvfb"]
fn overlapping_regions_come_from_one_capture_with_exact_pixels() {
    let f = Fixture::new("x11-regions");
    let display = Display::new(&f, "96x64x24");
    display.paint(display.root, (96, 64), color);
    let list = displays(&display, &f);
    assert_eq!(list.as_array().unwrap().len(), 1);
    let id = list[0]["id"].to_string().replace('"', "");
    let output = f.directory("regions");
    let regions = [[0, 0, 48, 40], [24, 16, 48, 32], [36, 24, 24, 24]];
    let mut command = display.command(&f);
    command.arg("capture-regions").arg(&output);
    for region in regions {
        command.arg(&id).args(region.map(|value| value.to_string()));
    }
    let result = success(command.output().unwrap()).remove(0);
    let names = ["region-01.png", "region-02.png", "region-03.png"];
    assert_eq!(result["files"], json!(names));
    assert_eq!(result["captured_displays"], 1);
    assert_eq!(result["completed"], 3);
    assert_eq!(std::fs::read_dir(&output).unwrap().count(), 3);
    for (name, [x, y, width, height]) in names.iter().zip(regions) {
        assert_eq!(pixels(&output.join(name)), expected(x, y, width, height));
    }
    f.no_user_state();
}

#[test]
#[ignore = "starts a private Xvfb"]
fn desktop_capture_ignores_font_dpi_and_refuses_incomplete_topology() {
    let f = Fixture::new("x11-desktop");
    let display = Display::new(&f, "96x64x24");
    display.paint(display.root, (96, 64), color);
    let capture = |target: &Path| {
        let mut command = display.command(&f);
        command.args(["capture", "desktop"]).arg(target);
        command
    };
    for dpi in [48, 96, 192] {
        display.set_dpi(dpi);
        let list = displays(&display, &f);
        assert_eq!([&list[0]["width"], &list[0]["height"]], [96, 64]);
        let target = f.path(&format!("desktop-{dpi}.png"));
        let result = success(capture(&target).output().unwrap()).remove(0);
        assert_eq!(result, json!({"width":96,"height":64}));
        assert_eq!(pixels(&target), expected(0, 0, 96, 64));
    }

    let recipe = json!({"version":1,"steps":[{"op":"redact","x":0,"y":0,"width":1,"height":1}]});
    std::fs::write(f.path("recipe.json"), recipe.to_string()).unwrap();
    let task = json!({"version":1,"source":{"type":"desktop"},"recipe":"recipe.json",
        "actions":[{"type":"save","path":"task.png"}]});
    std::fs::write(f.path("task.json"), task.to_string()).unwrap();
    let run = |action: &str| {
        let output = display.command(&f).args(["task", action, "task.json"]).output();
        success(output.unwrap())
    };
    run("validate");
    assert!(!f.path("task.png").exists());
    assert_eq!(run("run").last().unwrap()["type"], "complete");
    let mut redacted = expected(0, 0, 96, 64);
    redacted.put_pixel(0, 0, Rgba([0, 0, 0, 255]));
    assert_eq!(pixels(&f.path("task.png")), redacted);

    let target = f.path("refused.png");
    let wayland = capture(&target)
        .env("XDG_SESSION_TYPE", "wayland")
        .env("WAYLAND_DISPLAY", "owned-missing-wayland")
        .output();
    refused(&wayland.unwrap());
    // Pixels exist on the right half, but no output owns them.
    display.split_monitor(48, 64);
    refused(&capture(&target).output().unwrap());
    assert!(!target.exists());
    f.no_user_state();
}

#[test]
#[ignore = "starts a private Xvfb"]
fn screen_color_uses_physical_pixels_and_stays_inside_its_monitor() {
    let f = Fixture::new("x11-color");
    let display = Display::new(&f, "96x64x24");
    display.paint(display.root, (96, 64), color);
    let id = displays(&display, &f)[0]["id"].to_string().replace('"', "");
    let sample = |x: i32, y: i32, global: bool| {
        let mut command = display.command(&f);
        command
            .args(["screen-color", &id])
            .args([x.to_string(), y.to_string()]);
        if global {
            command.arg("--global");
        }
        command.output().unwrap()
    };
    let check = |x: i32, y: i32| {
        for global in [false, true] {
            let result = success(sample(x, y, global)).remove(0);
            let rgba = color(x as u32, y as u32);
            let hex: String = rgba.iter().map(|byte| format!("{byte:02X}")).collect();
            assert_eq!(result["rgba"], json!(rgba));
            assert_eq!(result["hex_rgba"], format!("#{hex}"));
            assert_eq!(result["encoding"], "capture_backend_rgba8");
            assert_eq!(result["cursor"], "excluded");
        }
    };
    for dpi in [96, 48, 192] {
        display.set_dpi(dpi);
        assert_eq!(displays(&display, &f)[0]["scale"], f64::from(dpi) / 96.);
        for (x, y) in [(0, 0), (95, 63), (17, 33), (94, 63)] {
            check(x, y);
        }
        refused(&sample(96, 0, false));
        refused(&sample(0, 64, false));
        refused(&sample(-1, 0, true));
    }
    display.split_monitor(48, 64);
    for dpi in [48, 192] {
        display.set_dpi(dpi);
        let list = displays(&display, &f);
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!([&list[0]["width"], &list[0]["height"]], [48, 64]);
        check(40, 30);
        refused(&sample(70, 30, false));
        refused(&sample(70, 30, true));
    }
    f.no_user_state();
}

const WIDTH: u16 = 96;
const HEIGHT: u16 = 80;
const TRIM: u16 = 4;
const DOCUMENT: u32 = 227;
const ADVANCE: u32 = 37;

/// Rows must not repeat, or the overlap search has more than one answer.
fn document(x: u32, row: u32) -> [u8; 4] {
    let value = (x * 17 + row * 991).wrapping_mul(0x85EB_CA6B);
    let [red, green, blue, _] = value.to_le_bytes();
    [red, green, blue, 255]
}

struct Scrolling<'a> {
    f: &'a Fixture,
    display: Display,
    window: u32,
    offset: u32,
    wheels: usize,
}

impl Scrolling<'_> {
    fn paint(&self) {
        self.display.paint(self.window, (WIDTH, HEIGHT), |x, y| {
            let body = u32::from(TRIM)..u32::from(HEIGHT - TRIM);
            if body.contains(&y) {
                document(x, self.offset + y - u32::from(TRIM))
            } else {
                [30, 40, 50, 255]
            }
        });
    }
    fn command(&self, target: &str, settle: u32) -> Command {
        let mut command = self.display.command(self.f);
        command
            .args(["scroll-capture", &self.window.to_string()])
            .arg(self.f.path(target))
            .args(["--region", "0", "0", &WIDTH.to_string(), &HEIGHT.to_string()])
            .args(["--wheel", "1", "--steps", "12", "--min-overlap", "16"])
            .args(["--trim-top", &TRIM.to_string(), "--trim-bottom", &TRIM.to_string()])
            .args(["--delay-ms", "100", "--settle-ms", &settle.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }
    /// Serves wheel events until the command exits; `wheel` runs once per scroll down.
    fn run(&mut self, command: &mut Command, mut wheel: impl FnMut(&mut Self, u32)) -> Output {
        let mut child = command.spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() >= deadline {
                child.kill().unwrap();
                panic!("Scrolling capture did not finish");
            }
            while let Some(event) = self.display.connection.poll_for_event().unwrap() {
                if matches!(&event, Event::ButtonPress(press) if press.detail == 5) {
                    self.wheels += 1;
                    wheel(self, child.id());
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        child.wait_with_output().unwrap()
    }
    fn focus(&self, target: u32) {
        self.display
            .connection
            .set_input_focus(InputFocus::PARENT, target, x11rb::CURRENT_TIME)
            .unwrap();
        self.display.sync();
    }
    fn owner(&self, pid: u32) {
        self.display
            .property(self.window, "_NET_WM_PID", AtomEnum::CARDINAL, &[pid]);
    }
}

#[test]
#[ignore = "starts a private Xvfb and scrolls only its own window"]
fn scrolling_capture_joins_the_document_and_stops_when_its_target_changes() {
    let f = Fixture::new("x11-scroll");
    let display = Display::new(&f, "160x128x24");
    let window = display.connection.generate_id().unwrap();
    display
        .connection
        .create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            display.root,
            20,
            20,
            WIDTH,
            HEIGHT,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .background_pixel(0)
                .event_mask(EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE),
        )
        .unwrap();
    display.property(window, "_NET_WM_STATE", AtomEnum::ATOM, &[]);
    for state in ["HIDDEN", "MAXIMIZED_VERT", "MAXIMIZED_HORZ"] {
        display.atom(&format!("_NET_WM_STATE_{state}"));
    }
    for name in ["_NET_CLIENT_LIST_STACKING", "_NET_ACTIVE_WINDOW"] {
        display.property(display.root, name, AtomEnum::WINDOW, &[window]);
    }
    display.connection.map_window(window).unwrap();
    display.sync();
    let mut scroll = Scrolling { f: &f, display, window, offset: 0, wheels: 0 };
    scroll.owner(std::process::id());
    scroll.focus(window);
    scroll.paint();

    let last = DOCUMENT - u32::from(HEIGHT - 2 * TRIM);
    let mut command = scroll.command("document.png", 50);
    let output = scroll.run(&mut command, |scroll, _| {
        scroll.offset = (scroll.offset + ADVANCE).min(last);
        scroll.paint();
    });
    let result = success(output).remove(0);
    assert_eq!([&result["width"], &result["height"]], [u32::from(WIDTH), DOCUMENT]);
    assert_eq!(result["stop_reason"], "unchanged");
    assert_eq!(result["complete"], true);
    assert_eq!(result["vertical_advances"], json!([37, 37, 37, 37, 7]));
    assert_eq!(result["scroll_actions"], 7);
    assert_eq!(result["captured_frames"], 8);
    assert_eq!(scroll.wheels, 7);
    let saved = f.path("document.png");
    let joined = RgbaImage::from_fn(WIDTH.into(), DOCUMENT, |x, y| Rgba(document(x, y)));
    assert_eq!(pixels(&saved), joined);
    let before = read(&saved);
    refused(&scroll.command("document.png", 50).output().unwrap());
    assert_eq!(read(&saved), before);

    scroll.focus(scroll.display.root);
    let mut command = scroll.command("unfocused.png", 50);
    let wheels = scroll.wheels;
    refused(&scroll.run(&mut command, |_, _| {}));
    assert_eq!(scroll.wheels, wheels, "input reached an unfocused target");
    scroll.focus(window);

    let mut command = scroll.command("canceled.png", 2000);
    let output = scroll.run(&mut command, |_, pid| {
        // SAFETY: the unreaped child still owns this process id.
        assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGTERM) }, 0);
    });
    refused(&output);
    assert!(String::from_utf8_lossy(&output.stderr).contains("canceled"));

    let mut command = scroll.command("changed.png", 50);
    let output = scroll.run(&mut command, |scroll, _| scroll.owner(1));
    refused(&output);
    assert!(String::from_utf8_lossy(&output.stderr).contains("changed"));
    scroll.owner(std::process::id());

    // A failed result line must not hide that the image was already saved.
    let mut command = scroll.command("saved.png", 50);
    command.stdout(std::fs::OpenOptions::new().write(true).open("/dev/full").unwrap());
    let output = scroll.run(&mut command, |_, _| {});
    assert!(!output.status.success() && f.path("saved.png").is_file());
    assert!(String::from_utf8_lossy(&output.stderr).contains("was saved"));

    for name in ["unfocused.png", "canceled.png", "changed.png"] {
        assert!(!f.path(name).exists(), "{name}");
    }
    let left_over = |entry: std::io::Result<std::fs::DirEntry>| {
        text(&json!(entry.unwrap().file_name().to_str().unwrap())).ends_with(".part")
    };
    assert!(!std::fs::read_dir(&f.0).unwrap().any(left_over));
    f.no_user_state();
}
