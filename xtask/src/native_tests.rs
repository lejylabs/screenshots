//! Runs the ignored Linux tests that need a private keyring or a private X server.
//! Nothing here opens the user's display, session bus or keyring.
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::{fs::DirBuilderExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::{ConnectionExt as _, MonitorInfo},
        xproto::{
            AtomEnum, ChangeGCAux, ChangeWindowAttributesAux, ConnectionExt as _, CoordMode, CreateGCAux, CreateWindowAux, EventMask, Point,
            PropMode, WindowClass,
        },
    },
    rust_connection::{DefaultStream, RustConnection},
    wrapper::ConnectionExt as _,
};

const DISPLAY_VARIABLES: [&str; 5] = ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DBUS_SESSION_BUS_ADDRESS", "AT_SPI_BUS_ADDRESS"];

struct Directory(PathBuf);
impl Directory {
    fn new(prefix: &str) -> Result<Self> {
        let path = std::env::temp_dir().join(format!("{prefix}{}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Owned(Child);
impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Selects the whole workspace, so `cargo test --workspace` has already built these binaries.
fn cargo_test(target: &[&str], filter: &[&str], environment: &[(&str, OsString)]) -> Result<()> {
    let mut command = Command::new("cargo");
    command.args(["test", "--locked", "--workspace"]).args(target);
    if filter.is_empty() {
        command.arg("--no-run");
    } else {
        command.args(["--", "--ignored", "--nocapture", "--test-threads=1"]).args(filter);
    }
    for name in DISPLAY_VARIABLES {
        command.env_remove(name);
    }
    command.envs(environment.iter().map(|(name, value)| (name, value)));
    ensure!(command.status()?.success(), "Tests failed: {target:?} {filter:?}");
    Ok(())
}

/// A session bus and keyring whose files live in a new private directory.
struct Keyring {
    address: String,
    // Stopped before their directory is removed.
    keyring: Owned,
    _bus: Owned,
    _directory: Directory,
}

impl Keyring {
    fn new(prefix: &str) -> Result<Self> {
        let directory = Directory::new(prefix)?;
        let private = |program: &str| {
            let mut command = Command::new(program);
            for name in DISPLAY_VARIABLES {
                command.env_remove(name);
            }
            for name in ["HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"] {
                command.env(name, &directory.0);
            }
            command.env_remove("GNOME_KEYRING_CONTROL").env_remove("SSH_AUTH_SOCK");
            command
        };
        let mut bus = Owned(
            private("dbus-daemon")
                .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
                .stdout(Stdio::piped())
                .spawn()
                .context("dbus-daemon must be installed")?,
        );
        let mut address = String::new();
        BufReader::new(bus.0.stdout.take().context("bus output")?).read_line(&mut address)?;
        let address = address.trim().to_owned();
        ensure!(address.starts_with("unix:"), "Private session bus did not start");
        let mut keyring = Owned(
            private("gnome-keyring-daemon")
                .args(["--foreground", "--unlock", "--components=secrets", "--control-directory"])
                .arg(&directory.0)
                .env("DBUS_SESSION_BUS_ADDRESS", &address)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .context("gnome-keyring-daemon must be installed")?,
        );
        // The password of the new, empty keyring; it protects nothing real.
        keyring.0.stdin.take().context("keyring input")?.write_all(b"synthetic\n")?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let reply = private("dbus-send")
                .args(["--session", "--print-reply", "--dest=org.freedesktop.DBus", "/org/freedesktop/DBus"])
                .args(["org.freedesktop.DBus.NameHasOwner", "string:org.freedesktop.secrets"])
                .env("DBUS_SESSION_BUS_ADDRESS", &address)
                .output()?;
            if String::from_utf8_lossy(&reply.stdout).contains("boolean true") {
                break;
            }
            ensure!(keyring.0.try_wait()?.is_none() && Instant::now() < deadline, "Private keyring did not start");
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(Self { address, keyring, _bus: bus, _directory: directory })
    }

    /// Whether a signal ended the service. A failed test alone leaves it running.
    fn crashed(&mut self) -> Result<bool> {
        Ok(self.keyring.0.try_wait()?.is_some_and(|status| status.signal().is_some()))
    }
}

fn uploads() -> Result<()> {
    let target = ["--test", "upload_servers"];
    cargo_test(&target, &[], &[])?;
    let run = |keyring: &Keyring| {
        let environment = [("DBUS_SESSION_BUS_ADDRESS", OsString::from(&keyring.address)), ("SHOTLET_PRIVATE_KEYRING", "owned".into())];
        // The empty filter selects every ignored test of this binary.
        cargo_test(&target, &[""], &environment)
    };
    let mut keyring = Keyring::new("shotlet-keyring-")?;
    let result = run(&keyring);
    // gnome-keyring-daemon itself crashes now and then. Only that earns one more run, with a new keyring.
    if result.is_err() && keyring.crashed()? {
        drop(keyring);
        println!("::warning::gnome-keyring-daemon crashed; running the upload tests once more with a new keyring");
        return run(&Keyring::new("shotlet-keyring-retry-")?);
    }
    result
}

/// The guarded core tests accept only a display number and directory made for them.
struct Display {
    connection: RustConnection,
    root: u32,
    environment: Vec<(&'static str, OsString)>,
    _server: Owned,
    _directory: Directory,
}

const PROTOCOL: &[u8] = b"MIT-MAGIC-COOKIE-1";

impl Display {
    fn new(prefix: &str, numbers: std::ops::Range<u16>, screen: &str) -> Result<Self> {
        let directory = Directory::new(prefix)?;
        let authority = directory.0.join("authority");
        let mut cookie = [0; 16];
        std::io::Read::read_exact(&mut fs::File::open("/dev/urandom")?, &mut cookie)?;
        let mut bytes = u16::MAX.to_be_bytes().to_vec(); // FamilyWild, never TCP.
        for field in [b"".as_slice(), b"", PROTOCOL, &cookie] {
            bytes.extend((field.len() as u16).to_be_bytes());
            bytes.extend(field);
        }
        let mut options = fs::OpenOptions::new();
        std::os::unix::fs::OpenOptionsExt::mode(options.write(true).create_new(true), 0o600).open(&authority)?.write_all(&bytes)?;
        let socket = |number: u16| PathBuf::from(format!("/tmp/.X11-unix/X{number}"));
        let free = |number: &u16| !Path::new(&format!("/tmp/.X{number}-lock")).exists() && !socket(*number).exists();
        let number = numbers.into_iter().find(free).context("No free private display number")?;
        let mut server = Owned(
            Command::new("Xvfb")
                .arg(format!(":{number}"))
                .args(["-displayfd", "1", "-screen", "0", screen, "-nolisten", "tcp", "-noreset", "-auth"])
                .arg(&authority)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .context("Xvfb must be installed")?,
        );
        let mut ready = String::new();
        BufReader::new(server.0.stdout.take().context("server output")?).read_line(&mut ready)?;
        ensure!(ready.trim() == number.to_string(), "Private Xvfb did not start");
        let (stream, _) = DefaultStream::from_unix_stream(std::os::unix::net::UnixStream::connect(socket(number))?)?;
        let connection = RustConnection::connect_to_stream_with_auth_info(stream, 0, PROTOCOL.to_vec(), cookie.to_vec())?;
        let environment =
            vec![("DISPLAY", format!(":{number}").into()), ("XAUTHORITY", authority.into()), ("XDG_SESSION_TYPE", "x11".into())];
        Ok(Self { root: connection.setup().roots[0].root, connection, environment, _server: server, _directory: directory })
    }

    fn test(&self, name: &str, extra: &[(&'static str, &str)]) -> Result<()> {
        let mut environment = self.environment.clone();
        environment.extend(extra.iter().map(|(name, value)| (*name, (*value).into())));
        cargo_test(&["--lib"], &["--exact", name], &environment)
    }

    /// Runs a test that creates its own windows. Like a window manager, this publishes the
    /// server's windows and the window states it knows, which a bare X server does not.
    fn test_managed(&self, name: &str) -> Result<()> {
        for state in ["_NET_WM_STATE_HIDDEN", "_NET_WM_STATE_MAXIMIZED_VERT", "_NET_WM_STATE_MAXIMIZED_HORZ"] {
            self.atom(state)?;
        }
        let (list, active) = (self.atom("_NET_CLIENT_LIST_STACKING")?, self.atom("_NET_ACTIVE_WINDOW")?);
        let publish = || -> Result<()> {
            let windows = self.connection.query_tree(self.root)?.reply()?.children;
            self.connection.change_property32(PropMode::REPLACE, self.root, list, AtomEnum::WINDOW, &windows)?;
            self.connection.sync()?;
            Ok(())
        };
        self.connection.change_property32(PropMode::REPLACE, self.root, active, AtomEnum::WINDOW, &[0])?;
        let events = ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY);
        self.connection.change_window_attributes(self.root, &events)?;
        publish()?;
        let finished = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let manager = scope.spawn(|| -> Result<()> {
                while !finished.load(Ordering::Acquire) {
                    if self.connection.poll_for_event()?.is_some() {
                        publish()?;
                    } else {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                Ok(())
            });
            let result = self.test(name, &[]);
            finished.store(true, Ordering::Release);
            result.and(manager.join().map_err(|_| anyhow::anyhow!("Private window manager panicked"))?)
        })
    }

    fn draw(&self, target: u32, points: impl IntoIterator<Item = (i16, i16, u32)>) -> Result<()> {
        let context = self.connection.generate_id()?;
        self.connection.create_gc(context, target, &CreateGCAux::new())?;
        for (x, y, pixel) in points {
            self.connection.change_gc(context, &ChangeGCAux::new().foreground(pixel))?;
            self.connection.poly_point(CoordMode::ORIGIN, target, context, &[Point { x, y }])?;
        }
        self.connection.free_gc(context)?;
        self.connection.sync()?;
        Ok(())
    }

    fn atom(&self, name: &str) -> Result<u32> {
        Ok(self.connection.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }
}

/// Pure primaries and a middle gray, in the server's own pixel layout.
fn palette(depth: u8) -> [u32; 5] {
    match depth {
        16 => [0, 0xf800, 0x07e0, 0x001f, 0x7bef],
        24 => [0, 0xff_0000, 0xff00, 0xff, 0x7f_8081],
        _ => [0, 0x3ff0_0000, 0xf_fc00, 0x3ff, 0x1ff8_0201],
    }
}

fn x11() -> Result<()> {
    cargo_test(&["--lib"], &[], &[])?;
    let managed = Display::new("shotlet-managed-", 440..480, "320x240x24")?;
    managed.test_managed("capture::tests::captures_only_its_synthetic_x11_window")?;
    drop(managed);

    let hidden = Display::new("shotlet-capture-hide-", 320..380, "64x64x24")?;
    hidden.test(
        "capture_visibility::tests::private_owned_x11_hidden_fixture_rejects_foreign_and_destroyed_windows",
        &[("SHOTLET_PRIVATE_HIDE_FIXTURE", "owned-native-window")],
    )?;
    drop(hidden);

    let desktop = Display::new("shotlet-desktop-", 380..440, "96x64x24")?;
    desktop.test(
        "desktop_composite::linux::tests::private_x11_restored_monitor_change_invalidates_desktop",
        &[("SHOTLET_PRIVATE_DESKTOP", "owned-96x64")],
    )?;
    drop(desktop);

    for depth in [16, 24, 30] {
        let display = Display::new("shotlet-x11-pixels-private-", 480..540, &format!("96x64x{depth}"))?;
        let window = display.connection.generate_id()?;
        display.connection.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            window,
            display.root,
            20,
            20,
            5,
            3,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().background_pixel(0),
        )?;
        display.connection.map_window(window)?;
        let list = display.atom("_NET_CLIENT_LIST_STACKING")?;
        display.connection.change_property32(PropMode::REPLACE, display.root, list, AtomEnum::WINDOW, &[window])?;
        let palette = palette(depth);
        for (target, left, top) in [(display.root, 3, 4), (window, 0, 0)] {
            let points = (0..15i16).map(|index| {
                let (x, y) = (index % 5, index / 5);
                (left + x, top + y, palette[((x + y) % 5) as usize])
            });
            display.draw(target, points)?;
        }
        display.test(
            "capture_native::platform::tests::private_x11_truecolor_root_region_and_window_pixels",
            &[("SHOTLET_PRIVATE_X11_PIXELS", "owned-truecolor"), ("SHOTLET_PRIVATE_X11_DEPTH", &depth.to_string())],
        )?;
    }

    let split = Display::new("shotlet-screen-tools-", 320..380, "96x64x24")?;
    split.draw(split.root, [(40, 30, 0xf0_160b), (70, 30, 0x05_c821)])?;
    let outputs = split.connection.randr_get_screen_resources(split.root)?.reply()?.outputs;
    for (name, x, outputs) in [("private-left", 0, outputs), ("private-right", 48, vec![])] {
        let monitor = MonitorInfo {
            name: split.atom(name)?,
            primary: false,
            automatic: false,
            x,
            y: 0,
            width: 48,
            height: 64,
            width_in_millimeters: 12,
            height_in_millimeters: 16,
            outputs,
        };
        split.connection.randr_set_monitor(split.root, monitor)?.check()?;
    }
    for dpi in ["48", "192"] {
        let resources = format!("Xft.dpi:\t{dpi}\n");
        split.connection.change_property8(
            PropMode::REPLACE,
            split.root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            resources.as_bytes(),
        )?;
        split.connection.sync()?;
        split.test(
            "capture_native::platform::tests::private_x11_physical_region_bounds_do_not_read_the_adjacent_raster",
            &[("SHOTLET_PRIVATE_X11_BOUNDS", "owned-48x64-raster"), ("SHOTLET_PRIVATE_X11_DPI", dpi)],
        )?;
    }
    Ok(())
}

pub fn main(args: &[String]) -> Result<()> {
    match args {
        [group] if group == "uploads" => uploads(),
        [group] if group == "x11" => x11(),
        _ => bail!("usage: cargo xtask native-tests uploads|x11"),
    }
}
