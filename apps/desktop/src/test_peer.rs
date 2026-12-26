//! Owned peer processes for Unix process-boundary tests: the test binary runs itself,
//! so no other interpreter or compiler is needed. No printer, capture or network access.
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, exit},
    time::Duration,
};

/// Arguments follow `--`, because some callers replace the environment.
pub(crate) fn command(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().expect("test executable"));
    command.args([
        "--exact",
        "test_peer::peer",
        "--nocapture",
        "--test-threads=1",
        "--",
        mode,
    ]);
    command
}

/// Does nothing in an ordinary test run, which passes no peer arguments.
#[test]
fn peer() {
    let mut args = std::env::args().skip_while(|arg| arg != "--").skip(1);
    let Some(mode) = args.next() else { return };
    let args: Vec<String> = args.collect();
    match mode.as_str() {
        "exact-frames" => exact_frames(Path::new(&args[0]), &args[1]),
        "probe" => probe(Path::new(&args[0]), &args[1]),
        "encoder" => encoder(Path::new(&args[0]), &args[1], args[2] == "hold"),
        "linger" => {
            enter(Path::new(&args[0]), &args[1]);
            std::thread::sleep(Duration::from_secs(30));
        }
        "print" => print_worker(&args[0]),
        other => panic!("Unknown peer mode {other}"),
    }
    exit(0);
}

fn group_id(group: &str) -> i32 {
    let group = group.parse().unwrap();
    // SAFETY: getpgrp has no preconditions.
    assert_eq!(unsafe { libc::getpgrp() }, group);
    group
}
/// Report this process id to the parent, after checking the borrowed group.
fn enter(marker: &Path, group: &str) {
    group_id(group);
    std::fs::write(marker, std::process::id().to_string()).unwrap();
}
fn stdin_bytes() -> Vec<u8> {
    let mut data = Vec::new();
    std::io::stdin().lock().read_to_end(&mut data).unwrap();
    data
}

fn exact_frames(output: &Path, group: &str) {
    enter(&output.with_extension("peer"), group);
    let frames = [[0, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255]];
    let expected: Vec<u8> = frames.iter().flat_map(|pixel| pixel.repeat(4)).collect();
    let data = stdin_bytes();
    assert_eq!(data, expected);
    std::fs::write(output, data).unwrap();
}

fn probe(marker: &Path, group: &str) {
    enter(&marker.with_extension("probe"), group);
    // SAFETY: signal 0 only checks that the group leader still exists.
    let alive = || assert_eq!(unsafe { libc::kill(group_id(group), 0) }, 0);
    alive();
    let hold = marker.with_extension("hold-probe").exists();
    std::thread::sleep(if hold {
        Duration::from_secs(30)
    } else {
        Duration::from_millis(100)
    });
    alive();
    println!("{{}}");
}

fn encoder(marker: &Path, group: &str, hold: bool) {
    enter(marker, group);
    let data = stdin_bytes();
    if hold {
        std::thread::sleep(Duration::from_secs(30));
    }
    assert_eq!(data.len(), 48);
}

fn pause() -> ! {
    loop {
        // SAFETY: pause has no preconditions; it returns only after a handled signal.
        unsafe { libc::pause() };
    }
}

fn print_worker(mode: &str) {
    use std::os::{fd::FromRawFd, unix::net::UnixStream};
    let trace = |stage: &str| {
        if std::env::var_os("SCREENSHOTS_PRINT_TEST_TRACE").is_some() {
            eprintln!("OWNED print child: {stage}");
        }
    };
    trace("start");
    let pipe = std::env::var("SCREENSHOTS_NATIVE_CAPTURE_PIPE").unwrap();
    let fields: Vec<&str> = pipe.split(':').collect();
    let [version, descriptor, parent, nonce] = fields[..] else {
        panic!("Invalid pipe {pipe}")
    };
    assert_eq!(version, "v1");
    assert_eq!(
        parent.parse::<u32>().unwrap(),
        std::os::unix::process::parent_id()
    );
    group_id(&std::process::id().to_string());
    // SAFETY: the parent passes this descriptor to exactly this process as its channel.
    let mut channel = unsafe { UnixStream::from_raw_fd(descriptor.parse().unwrap()) };
    channel
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    channel
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut received = [0; 24];
    channel.read_exact(&mut received).unwrap();
    assert_eq!(&received[..8], b"PRINTv1\n");
    assert_eq!(
        received[8..],
        uuid::Uuid::parse_str(nonce).unwrap().into_bytes()
    );
    trace("handshake-received");
    match mode {
        "accept" => channel.write_all(b"ACCEPT1\n").unwrap(),
        "reject" => exit(2),
        "unknown" => exit(3),
        "missing-ack" => {}
        "wrong-ack" => channel.write_all(b"WRONG!!\n").unwrap(),
        // A rejected outcome plus a retained descendant must be reaped as one family.
        "extra-descendant" => {
            // SAFETY: the child only calls the async-signal-safe pause.
            if unsafe { libc::fork() } == 0 {
                pause();
            }
            exit(3);
        }
        "hang" => pause(),
        other => panic!("Unknown print mode {other}"),
    }
}
