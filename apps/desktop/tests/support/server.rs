//! Loopback HTTP(S) and FTP(S) servers owned by one test; no request leaves this machine.
#![allow(dead_code, reason = "each test binary uses only a part of this module")]

use crate::support::Fixture;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::{
    collections::BTreeMap,
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

/// A short-lived certificate for 127.0.0.1. Only commands given its path trust it.
pub struct Tls {
    pub certificate: PathBuf,
    config: Arc<rustls::ServerConfig>,
}

impl Tls {
    pub fn new(f: &Fixture) -> Self {
        let (certificate, key) = (f.path("tls.crt"), f.path("tls.key"));
        let output = Command::new("openssl")
            .args(["req", "-x509", "-newkey", "rsa:2048", "-sha256", "-nodes"])
            .args(["-days", "2", "-subj", "/CN=localhost"])
            .args(["-addext", "subjectAltName=IP:127.0.0.1,DNS:localhost"])
            .args(["-addext", "basicConstraints=critical,CA:FALSE"])
            .args(["-addext", "extendedKeyUsage=serverAuth", "-keyout"])
            .arg(&key)
            .arg("-out")
            .arg(&certificate)
            .output()
            .expect("OpenSSL must be installed");
        assert!(output.status.success(), "{output:?}");
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from_pem_file(&certificate).unwrap()],
                PrivateKeyDer::from_pem_file(&key).unwrap(),
            )
            .unwrap();
        Self {
            certificate,
            config: Arc::new(config),
        }
    }
}

trait Stream: Read + Write {}
impl<T: Read + Write> Stream for T {}

/// `None` when the client refuses the certificate, which some tests expect.
fn accept(raw: TcpStream, tls: Option<&Arc<rustls::ServerConfig>>) -> Option<Box<dyn Stream>> {
    raw.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    raw.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    let Some(config) = tls else {
        return Some(Box::new(raw));
    };
    let mut raw = raw;
    let mut session = rustls::ServerConnection::new(config.clone()).unwrap();
    while session.is_handshaking() {
        session.complete_io(&mut raw).ok()?;
    }
    Some(Box::new(rustls::StreamOwned::new(session, raw)))
}

/// `None` at a clean or broken end of the connection.
fn line(stream: &mut dyn Stream) -> Option<String> {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n") {
        assert!(bytes.len() < 16384, "Oversized line");
        let mut byte = [0];
        match stream.read(&mut byte) {
            Ok(1) => bytes.push(byte[0]),
            _ => return None,
        }
    }
    bytes.truncate(bytes.len() - 2);
    Some(String::from_utf8(bytes).unwrap())
}

/// Accepts connections one after another until dropped. A failed check in the handler
/// ends the thread and is raised again by `finish`.
struct Listener {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    fn new(mut session: impl FnMut(TcpStream) + Send + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::spawn(move || {
            for raw in listener.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                session(raw.unwrap());
            }
        });
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }
    fn finish(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
        let result = thread.join();
        if !std::thread::panicking() {
            result.expect("Private server check failed");
        }
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        self.finish();
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub target: String,
    /// Lowercase names; a repeated header is refused.
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}
impl Request {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap()
    }
    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

pub struct Response {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}
impl Response {
    pub fn new(status: u16, kind: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: vec![("Content-Type", kind.into())],
            body: body.into(),
        }
    }
    pub fn json(status: u16, value: &serde_json::Value) -> Self {
        Self::new(status, "application/json", value.to_string())
    }
    pub fn with(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }
}

pub struct Http {
    pub origin: String,
    requests: Arc<Mutex<Vec<Request>>>,
    listener: Listener,
}

impl Http {
    pub fn new(
        tls: Option<&Tls>,
        mut handler: impl FnMut(&Request) -> Response + Send + 'static,
    ) -> Self {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let records = requests.clone();
        let config = tls.map(|tls| tls.config.clone());
        let listener = Listener::new(move |raw| {
            let Some(mut stream) = accept(raw, config.as_ref()) else {
                return;
            };
            let Some(first) = line(&mut *stream) else {
                return;
            };
            let [method, target, "HTTP/1.1"] = first.split(' ').collect::<Vec<_>>()[..] else {
                panic!("Invalid request line {first}");
            };
            let mut headers = BTreeMap::new();
            loop {
                let header = line(&mut *stream).expect("truncated headers");
                let Some((name, value)) = header.split_once(':') else {
                    assert!(header.is_empty());
                    break;
                };
                let previous = headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
                assert!(previous.is_none(), "Repeated header {name}");
            }
            assert!(!headers.contains_key("transfer-encoding"));
            let length = headers.get("content-length").map_or(0, |value| value.parse().unwrap());
            assert!(length <= 2 * 1024 * 1024);
            let mut body = vec![0; length];
            stream.read_exact(&mut body).unwrap();
            let request = Request {
                method: method.into(),
                target: target.into(),
                headers,
                body,
            };
            let response = handler(&request);
            records.lock().unwrap().push(request);
            let mut head = format!("HTTP/1.1 {} Fixture\r\n", response.status);
            for (name, value) in response.headers {
                head += &format!("{name}: {value}\r\n");
            }
            head += &format!("Content-Length: {}\r\nConnection: close\r\n\r\n", response.body.len());
            // A client that refuses the answer may already have closed the connection.
            let _ = stream.write_all(&[head.as_bytes(), &response.body].concat());
            let _ = stream.flush();
        });
        let scheme = if tls.is_some() { "https" } else { "http" };
        Self {
            origin: format!("{scheme}://{}", listener.address),
            requests,
            listener,
        }
    }
    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }
    #[track_caller]
    pub fn last(&self) -> Request {
        self.requests().pop().expect("no request arrived")
    }
    pub fn finish(mut self) {
        self.listener.finish();
    }
}

/// Accepts one synthetic account and stores uploads in memory.
pub struct Ftp {
    pub port: u16,
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    listener: Listener,
}

impl Ftp {
    pub const USER: &str = "synthetic";
    pub const PASSWORD: &str = "synthetic-provider-password";

    pub fn new(tls: Option<&Tls>) -> Self {
        let files = Arc::new(Mutex::new(BTreeMap::new()));
        let stored = files.clone();
        let config = tls.map(|tls| tls.config.clone());
        let listener = Listener::new(move |raw| {
            ftp_session(raw, config.as_ref(), &stored);
        });
        Self {
            port: listener.address.port(),
            files,
            listener,
        }
    }
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        self.files.lock().unwrap().clone()
    }
    pub fn finish(mut self) {
        self.listener.finish();
    }
}

fn ftp_session(
    raw: TcpStream,
    tls: Option<&Arc<rustls::ServerConfig>>,
    files: &Mutex<BTreeMap<String, Vec<u8>>>,
) {
    let upgrade = raw.try_clone().unwrap();
    let mut upgrade = Some(upgrade);
    let mut stream = accept(raw, None).unwrap();
    let (mut encrypted, mut private, mut user, mut authenticated) = (false, false, false, false);
    let mut passive: Option<TcpListener> = None;
    let mut reply = "220 private synthetic server".to_owned();
    loop {
        // Empty after AUTH, whose reply had to precede the handshake.
        if !reply.is_empty() {
            let sent = stream.write_all(format!("{reply}\r\n").as_bytes());
            if sent.and_then(|()| stream.flush()).is_err() {
                return;
            }
        }
        let Some(command) = line(&mut *stream) else {
            return;
        };
        let (operation, argument) = command.split_once(' ').unwrap_or((&command, ""));
        reply = match operation.to_ascii_uppercase().as_str() {
            "AUTH" => {
                assert!(tls.is_some() && matches!(argument, "TLS" | "SSL"));
                let raw = upgrade.take().expect("AUTH was sent twice");
                stream.write_all(b"234 start TLS\r\n").unwrap();
                let Some(upgraded) = accept(raw, tls) else {
                    return;
                };
                stream = upgraded;
                encrypted = true;
                String::new()
            }
            "USER" => {
                assert!(argument == Ftp::USER && encrypted == tls.is_some());
                user = true;
                "331 password required".into()
            }
            "PASS" => {
                assert!(user && argument == Ftp::PASSWORD && encrypted == tls.is_some());
                authenticated = true;
                "230 logged in".into()
            }
            "PBSZ" => {
                assert!(encrypted && argument == "0");
                "200 accepted".into()
            }
            "PROT" => {
                assert!(encrypted && argument == "P");
                private = true;
                "200 private data channel".into()
            }
            "PWD" => "257 \"/\"".into(),
            "SYST" => "215 UNIX Type: L8".into(),
            "FEAT" => "211 no extensions".into(),
            "TYPE" | "OPTS" => "200 accepted".into(),
            "CWD" => {
                assert!(authenticated && matches!(argument, "/" | "uploads" | "/uploads"));
                "250 changed directory".into()
            }
            "EPSV" => {
                assert!(authenticated);
                let data = TcpListener::bind(("127.0.0.1", 0)).unwrap();
                let port = data.local_addr().unwrap().port();
                passive = Some(data);
                format!("229 Entering Extended Passive Mode (|||{port}|)")
            }
            "STOR" => {
                assert!(authenticated && private == tls.is_some());
                let name = argument.rsplit('/').next().unwrap().to_owned();
                let (stem, extension) = name.split_once('.').unwrap();
                assert!(stem.len() == 32 && stem.bytes().all(|byte| byte.is_ascii_hexdigit()));
                assert!(!extension.is_empty());
                stream.write_all(b"150 opening data connection\r\n").unwrap();
                stream.flush().unwrap();
                let (raw, _) = passive.take().unwrap().accept().unwrap();
                let mut data = accept(raw, tls).expect("data channel refused");
                let mut bytes = Vec::new();
                if let Err(error) = data.read_to_end(&mut bytes) {
                    // Some TLS clients close the socket without a closing record.
                    assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
                }
                assert!(files.lock().unwrap().insert(name, bytes).is_none());
                "226 upload complete".into()
            }
            "QUIT" => {
                let _ = stream.write_all(b"221 goodbye\r\n");
                let _ = stream.flush();
                return;
            }
            other => panic!("Unexpected FTP command {other}"),
        };
    }
}
