//! Explicit Unix end-to-end check: synthetic pixels -> isolated CLI helper -> private IPP.
//! Uses an ephemeral 127.0.0.1 listener and no CUPS daemon, queue or printer device.
//! A missing queue must fail after one exact query, without discovery or provisioning.
#![cfg(unix)]

use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const LIMIT: usize = 1024 * 1024;
const QUERY: u16 = 0x000b;
const PRINT_JOB: u16 = 2;
type Attributes = HashMap<String, Vec<Vec<u8>>>;

#[derive(Clone)]
struct Request {
    operation: u16,
    names: Attributes,
    document: Vec<u8>,
}

fn attr(output: &mut Vec<u8>, tag: u8, name: &str, value: &[u8]) {
    output.push(tag);
    for part in [name.as_bytes(), value] {
        output.extend((part.len() as u16).to_be_bytes());
        output.extend(part);
    }
}
fn integer(value: i32) -> Vec<u8> {
    value.to_be_bytes().to_vec()
}

fn parse_ipp(data: &[u8]) -> Request {
    assert!((8..=LIMIT).contains(&data.len()));
    let operation = u16::from_be_bytes([data[2], data[3]]);
    let mut rest = &data[8..];
    let mut names = Attributes::new();
    let mut previous = String::new();
    fn field<'a>(rest: &mut &'a [u8]) -> &'a [u8] {
        let length = usize::from(u16::from_be_bytes([rest[0], rest[1]]));
        let value = &rest[2..2 + length];
        *rest = &rest[2 + length..];
        value
    }
    while let Some((&tag, tail)) = rest.split_first() {
        rest = tail;
        if tag == 3 {
            return Request {
                operation,
                names,
                document: rest.to_vec(),
            };
        }
        if tag < 0x10 {
            continue;
        }
        let name = field(&mut rest);
        if !name.is_empty() {
            previous = String::from_utf8(name.to_vec()).unwrap();
        }
        let value = field(&mut rest).to_vec();
        names.entry(previous.clone()).or_default().push(value);
    }
    panic!("IPP request lacks end-of-attributes");
}

fn line(reader: &mut impl BufRead) -> String {
    let mut line = String::new();
    reader.take(8192).read_line(&mut line).unwrap();
    line.strip_suffix("\r\n").expect("CRLF line").to_owned()
}

/// Read one HTTP request, or `None` when the client closed an idle connection.
fn body(reader: &mut BufReader<TcpStream>) -> Option<Vec<u8>> {
    if reader.fill_buf().map_or(true, |buffer| buffer.is_empty()) {
        return None;
    }
    assert!(line(reader).starts_with("POST /printers/private-fixture HTTP/1.1"));
    let (mut length, mut chunked) = (0, false);
    loop {
        let header = line(reader);
        if header.is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').unwrap();
        match (name.to_ascii_lowercase().as_str(), value.trim()) {
            ("content-length", value) => length = value.parse().unwrap(),
            ("transfer-encoding", value) => chunked = value.eq_ignore_ascii_case("chunked"),
            ("expect", _) => reader
                .get_mut()
                .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                .unwrap(),
            _ => {}
        }
    }
    let mut data = Vec::new();
    let mut part = |reader: &mut BufReader<TcpStream>, length: usize| {
        assert!(length <= LIMIT - data.len());
        let start = data.len();
        data.resize(start + length, 0);
        reader.read_exact(&mut data[start..]).unwrap();
    };
    if chunked {
        loop {
            let size = line(reader);
            let size = usize::from_str_radix(size.split(';').next().unwrap().trim(), 16).unwrap();
            if size == 0 {
                assert!(line(reader).is_empty());
                break;
            }
            part(reader, size);
            assert!(line(reader).is_empty());
        }
    } else {
        assert!(length > 0);
        part(reader, length);
    }
    Some(data)
}

fn respond(data: &[u8], request: &Request, missing: bool, port: u16) -> Vec<u8> {
    let mut result = data[..2].to_vec();
    result.extend(if missing { [4, 6] } else { [0, 0] });
    result.extend(&data[4..8]);
    result.push(1);
    attr(&mut result, 0x47, "attributes-charset", b"utf-8");
    attr(&mut result, 0x48, "attributes-natural-language", b"en");
    let base = format!("ipp://127.0.0.1:{port}");
    if missing {
        assert!(request.operation == QUERY && request.document.is_empty());
    } else if request.operation == QUERY {
        assert!(request.document.is_empty());
        result.push(4);
        let uri = format!("{base}/printers/private-fixture");
        for (tag, name, value) in [
            (0x45, "printer-uri-supported", uri.as_bytes()),
            (0x42, "printer-name", b"private-fixture"),
            (0x41, "printer-info", b"Owned synthetic printer fixture"),
            (0x23, "printer-state", &integer(3)),
            (0x22, "printer-is-accepting-jobs", &[1]),
            (0x22, "printer-is-temporary", &[0]),
            (0x21, "printer-type", &integer(0)),
            (0x22, "printer-is-shared", &[0]),
            (0x49, "document-format-supported", b"application/postscript"),
            (0x49, "document-format-default", b"application/postscript"),
            (0x44, "uri-security-supported", b"none"),
            (0x44, "uri-authentication-supported", b"none"),
            (0x44, "ipp-versions-supported", b"1.1"),
            (0x44, "compression-supported", b"none"),
            (0x44, "media-supported", b"iso_a4_210x297mm"),
            (0x44, "media-default", b"iso_a4_210x297mm"),
            (0x21, "copies-default", &integer(1)),
            (0x33, "copies-supported", &[integer(1), integer(1)].concat()),
            (0x44, "sides-supported", b"one-sided"),
            (0x23, "operations-supported", &integer(2)),
            (0x23, "", &integer(11)),
        ] {
            attr(&mut result, tag, name, value);
        }
    } else {
        assert_eq!(request.operation, PRINT_JOB, "Unexpected IPP operation");
        assert!(request.document.starts_with(b"%!PS-Adobe-3.0"));
        for (name, value) in [
            ("ipp-attribute-fidelity", vec![1]),
            ("requesting-user-name", b"screenshots".to_vec()),
            ("job-name", b"Screenshot".to_vec()),
            ("copies", integer(1)),
            ("number-up", integer(1)),
            ("orientation-requested", integer(3)),
            ("media", b"iso_a4_210x297mm".to_vec()),
            ("sides", b"one-sided".to_vec()),
            ("print-scaling", b"none".to_vec()),
            ("job-sheets", b"none".to_vec()),
            ("page-ranges", [integer(1), integer(1)].concat()),
        ] {
            assert_eq!(request.names.get(name), Some(&vec![value]), "{name}");
        }
        result.push(2);
        attr(&mut result, 0x21, "job-id", &integer(37));
        attr(
            &mut result,
            0x45,
            "job-uri",
            format!("{base}/jobs/37").as_bytes(),
        );
        attr(&mut result, 0x23, "job-state", &integer(3));
    }
    result.push(3);
    result
}

#[derive(Default)]
struct Shared {
    requests: Mutex<Vec<Request>>,
    missing: AtomicBool,
    stop: AtomicBool,
}
impl Shared {
    fn documents(&self) -> Vec<Vec<u8>> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|item| item.operation == PRINT_JOB)
            .map(|item| item.document.clone())
            .collect()
    }
}

fn serve(listener: TcpListener, shared: &Shared) {
    let port = listener.local_addr().unwrap().port();
    for stream in listener.incoming() {
        if shared.stop.load(Ordering::SeqCst) {
            return;
        }
        let stream = stream.unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(stream);
        while let Some(data) = body(&mut reader) {
            let request = parse_ipp(&data);
            {
                let mut requests = shared.requests.lock().unwrap();
                requests.push(request.clone());
                assert!(requests.len() <= 16, "Unexpected IPP request loop");
            }
            let result = respond(&data, &request, shared.missing.load(Ordering::SeqCst), port);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/ipp\r\nContent-Length: {}\r\n\r\n",
                result.len()
            );
            reader
                .get_mut()
                .write_all(&[head.as_bytes(), &result].concat())
                .unwrap();
        }
    }
}

fn run(source: &Path, options: &[&str], close_stdout: bool) -> (ExitStatus, Vec<u8>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_screenshots"))
        .arg("print-image")
        .arg(source)
        .args(options)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(if close_stdout {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .spawn()
        .unwrap();
    if close_stdout {
        drop(child.stdout.take());
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("Private CLI fixture timed out");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let result = child.wait_with_output().unwrap();
    let output = [result.stdout, result.stderr].concat();
    assert!(
        output.len() <= 8192,
        "Private CLI fixture diagnostics exceeded 8 KiB"
    );
    (result.status, output)
}

fn synthetic_png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .add_text_chunk(
            "Comment".into(),
            "PRIVATE_FIXTURE_METADATA_MUST_NOT_PRINT".into(),
        )
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[1, 2, 3, 255, 0, 0, 0, 0])
        .unwrap();
    writer.finish().unwrap();
    bytes
}

fn contains(document: &[u8], text: &str) -> usize {
    document
        .windows(text.len())
        .filter(|window| *window == text.as_bytes())
        .count()
}

#[test]
#[ignore = "requires the native CUPS client library; prints only to a private loopback IPP server"]
fn private_ipp_accepts_one_stripped_page_and_refuses_a_missing_queue() {
    let directory =
        std::env::temp_dir().join(format!("screenshots-private-ipp-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&directory).unwrap();
    let source = directory.join("synthetic.png");
    let original = synthetic_png();
    std::fs::write(&source, &original).unwrap();

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let shared = Arc::new(Shared::default());
    let server = std::thread::spawn({
        let shared = shared.clone();
        move || serve(listener, &shared)
    });
    let count = || shared.requests.lock().unwrap().len();

    let (status, _) = run(&source, &["--paper", "a4"], false);
    assert!(!status.success() && count() == 0);

    let address_text = address.to_string();
    let options = [
        "--printer",
        "private-fixture",
        "--paper",
        "a4",
        "--server",
        &address_text,
    ];
    shared.missing.store(true, Ordering::SeqCst);
    let (status, output) = run(&source, &options, false);
    assert!(!status.success() && contains(&output, "before submission") > 0);
    assert_eq!(count(), 1);

    shared.missing.store(false, Ordering::SeqCst);
    let (status, output) = run(&source, &options, false);
    assert!(status.success(), "{}", String::from_utf8_lossy(&output));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&output).unwrap(),
        serde_json::json!({"status":"accepted_by_spooler","physical_delivery":"unverified","copies":1,"pages":1})
    );
    let documents = shared.documents();
    assert_eq!(documents.len(), 1);
    let document = &documents[0];
    assert!(document.ends_with(b"%%EOF\n"));
    assert_eq!(contains(document, "PRIVATE_FIXTURE_METADATA"), 0);
    assert!(contains(document, "010203ffffff") > 0);
    assert_eq!(contains(document, "showpage"), 1);

    // A closed stdout must fail without submitting the explicitly requested job twice.
    let (status, _) = run(&source, &options, true);
    assert!(!status.success());
    let after = shared.documents();
    assert!(after.len() == 2 && after[1] == *document);
    assert_eq!(std::fs::read(&source).unwrap(), original);

    shared.stop.store(true, Ordering::SeqCst);
    drop(TcpStream::connect(address).unwrap());
    server.join().unwrap();
    std::fs::remove_dir_all(directory).unwrap();
}
