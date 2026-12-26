//! An authenticated Xvfb owned by one test. The user's display is never opened.
#![allow(dead_code, reason = "each test binary uses only a part of this module")]

use crate::support::Fixture;
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};
use x11rb::{
    connection::Connection,
    protocol::{
        randr::{ConnectionExt as _, MonitorInfo},
        xproto::{AtomEnum, ChangeGCAux, ConnectionExt as _, CreateGCAux, Point, PropMode},
    },
    rust_connection::{DefaultStream, RustConnection},
    wrapper::ConnectionExt as _,
};

pub struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct Display {
    pub connection: RustConnection,
    pub root: u32,
    name: String,
    authority: PathBuf,
    // Dropped after the connection.
    _server: Server,
}

const PROTOCOL: &[u8] = b"MIT-MAGIC-COOKIE-1";

fn write_authority(path: &Path, cookie: &[u8]) {
    let mut bytes = u16::MAX.to_be_bytes().to_vec(); // FamilyWild, never TCP.
    for field in [b"".as_slice(), b"", PROTOCOL, cookie] {
        bytes.extend((field.len() as u16).to_be_bytes());
        bytes.extend(field);
    }
    std::fs::write(path, bytes).unwrap();
}

impl Display {
    pub fn new(fixture: &Fixture, screen: &str) -> Self {
        let authority = fixture.path("authority");
        let cookie = *uuid::Uuid::new_v4().as_bytes();
        write_authority(&authority, &cookie);
        // Xvfb picks a free number and reports it only once it accepts connections.
        let mut server = Server(
            Command::new("Xvfb")
                .args(["-displayfd", "1", "-screen", "0", screen])
                .args(["-nolisten", "tcp", "-noreset", "-auth"])
                .arg(&authority)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .expect("Xvfb must be installed"),
        );
        let mut number = String::new();
        BufReader::new(server.0.stdout.take().unwrap())
            .read_line(&mut number)
            .unwrap();
        let number: u16 = number.trim().parse().expect("Xvfb did not start");
        let socket = std::os::unix::net::UnixStream::connect(format!("/tmp/.X11-unix/X{number}"));
        let (stream, _) = DefaultStream::from_unix_stream(socket.unwrap()).unwrap();
        let connection = RustConnection::connect_to_stream_with_auth_info(
            stream,
            0,
            PROTOCOL.to_vec(),
            cookie.to_vec(),
        )
        .unwrap();
        Self {
            root: connection.setup().roots[0].root,
            connection,
            name: format!(":{number}"),
            authority,
            _server: server,
        }
    }
    pub fn command(&self, fixture: &Fixture) -> Command {
        let mut command = fixture.command();
        command
            .env("DISPLAY", &self.name)
            .env("XAUTHORITY", &self.authority)
            .env("XDG_SESSION_TYPE", "x11")
            .env("MESA_SHADER_CACHE_DISABLE", "true");
        command
    }
    pub fn sync(&self) {
        self.connection.sync().unwrap();
    }
    pub fn atom(&self, name: &str) -> u32 {
        let cookie = self.connection.intern_atom(false, name.as_bytes());
        cookie.unwrap().reply().unwrap().atom
    }
    pub fn property(&self, target: u32, name: &str, kind: AtomEnum, values: &[u32]) {
        self.connection
            .change_property32(PropMode::REPLACE, target, self.atom(name), kind, values)
            .unwrap();
        self.sync();
    }
    /// Draws one server-side point per pixel, independent of any capture code.
    pub fn paint(&self, target: u32, size: (u16, u16), color: impl Fn(u32, u32) -> [u8; 4]) {
        let context = self.connection.generate_id().unwrap();
        self.connection
            .create_gc(context, target, &CreateGCAux::new())
            .unwrap();
        for y in 0..size.1 {
            for x in 0..size.0 {
                let [red, green, blue, _] = color(x.into(), y.into());
                let pixel = u32::from_be_bytes([0, red, green, blue]);
                self.connection
                    .change_gc(context, &ChangeGCAux::new().foreground(pixel))
                    .unwrap();
                let point = Point { x: x as i16, y: y as i16 };
                self.connection
                    .poly_point(x11rb::protocol::xproto::CoordMode::ORIGIN, target, context, &[point])
                    .unwrap();
            }
        }
        self.connection.free_gc(context).unwrap();
        self.sync();
    }
    pub fn set_dpi(&self, dpi: u32) {
        self.connection
            .change_property8(
                PropMode::REPLACE,
                self.root,
                AtomEnum::RESOURCE_MANAGER,
                AtomEnum::STRING,
                format!("Xft.dpi:\t{dpi}\n").as_bytes(),
            )
            .unwrap();
        self.sync();
    }
    /// Splits the root into two halves; only the left one owns the real output.
    pub fn split_monitor(&self, width: u16, height: u16) {
        let resources = self.connection.randr_get_screen_resources(self.root);
        let outputs = resources.unwrap().reply().unwrap().outputs;
        for (name, x, outputs) in [("private-left", 0, outputs), ("private-right", width, vec![])] {
            let monitor = MonitorInfo {
                name: self.atom(name),
                primary: false,
                automatic: false,
                x: x as i16,
                y: 0,
                width,
                height,
                width_in_millimeters: 12,
                height_in_millimeters: 16,
                outputs,
            };
            self.connection
                .randr_set_monitor(self.root, monitor)
                .unwrap()
                .check()
                .unwrap();
        }
    }
}
