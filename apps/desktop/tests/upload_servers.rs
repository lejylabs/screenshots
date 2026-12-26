//! Uploads with credentials against private loopback servers. Run them with
//! `cargo xtask native-tests uploads`: it provides a keyring that is not the user's.
#![cfg(target_os = "linux")]

#[path = "support/server.rs"]
mod server;
mod support;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use server::{Ftp, Http, Request, Response, Tls};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsStr,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};
use support::{Fixture, read, success, text};

/// Private keyring, trusted test certificate, and removal of every stored credential.
struct Session {
    f: Fixture,
    tls: Tls,
    secrets: Vec<String>,
    cleanup: Vec<Vec<PathBuf>>,
}

impl Session {
    fn new(name: &str) -> Self {
        assert_eq!(
            std::env::var("SCREENSHOTS_PRIVATE_KEYRING").as_deref(),
            Ok("owned"),
            "Run `cargo xtask native-tests uploads`; it never touches the user's keyring"
        );
        let f = Fixture::new(name);
        let tls = Tls::new(&f);
        Self {
            f,
            tls,
            secrets: Vec::new(),
            cleanup: Vec::new(),
        }
    }
    fn command(&self) -> Command {
        let mut command = self.f.command();
        let bus = std::env::var_os("DBUS_SESSION_BUS_ADDRESS").unwrap();
        command
            .env("DBUS_SESSION_BUS_ADDRESS", bus)
            .env("SSL_CERT_FILE", &self.tls.certificate)
            .env("NO_PROXY", "*");
        command
    }
    fn run(&self, arguments: &[&dyn AsRef<OsStr>], input: &[u8]) -> Output {
        let mut child = self
            .command()
            .args(arguments.iter().map(|value| value.as_ref()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A command that refuses early may not read its input.
        let _ = child.stdin.take().unwrap().write_all(input);
        let output = child.wait_with_output().unwrap();
        self.check_secrets(&output);
        output
    }
    #[track_caller]
    fn check_secrets(&self, output: &Output) {
        for stream in [&output.stdout, &output.stderr] {
            let stream = String::from_utf8_lossy(stream);
            // Never print the stream itself: it would contain the secret.
            let leaked = self.secrets.iter().any(|secret| stream.contains(secret));
            assert!(!leaked, "a command printed a credential");
        }
    }
    #[track_caller]
    fn ok(&self, arguments: &[&dyn AsRef<OsStr>], input: &[u8]) -> Value {
        success(self.run(arguments, input)).pop().unwrap()
    }
    #[track_caller]
    fn refused(&self, arguments: &[&dyn AsRef<OsStr>], reason: &str) {
        let output = self.run(arguments, b"");
        assert!(!output.status.success() && output.stdout.is_empty());
        let error = String::from_utf8_lossy(&output.stderr).to_lowercase();
        assert!(error.contains(reason), "{error}");
    }
    fn json(&self, name: &str, value: &Value) -> PathBuf {
        let path = self.f.path(name);
        std::fs::write(&path, value.to_string()).unwrap();
        path
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.f.path(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
    fn remove_later(&mut self, arguments: &[&dyn AsRef<OsStr>]) {
        let arguments = arguments.iter().map(|value| value.as_ref().into());
        self.cleanup.push(arguments.collect());
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        for arguments in &self.cleanup {
            let _ = self.command().args(arguments).output();
        }
    }
}

fn reference() -> String {
    format!("test-{}", uuid::Uuid::new_v4())
}
fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
}
/// RFC 2104 for keys up to one block.
fn hmac(key: &[u8], message: &str) -> Vec<u8> {
    assert!(key.len() <= 64);
    let pad = |fill: u8| -> Vec<u8> {
        (0..64).map(|index| key.get(index).unwrap_or(&0) ^ fill).collect()
    };
    let inner = Sha256::digest([pad(0x36), message.as_bytes().to_vec()].concat());
    Sha256::digest([pad(0x5c), inner.to_vec()].concat()).to_vec()
}

const ACCESS_KEY: &str = "SYNTHETICACCESSKEY";
const SECRET_KEY: &str = "SyntheticSecretKeyForLocalTestOnly0123456789";

/// Computes the AWS Signature Version 4 again from the received request.
fn verify_signature(request: &Request) {
    const SIGNED: &str = "content-type;host;if-none-match;x-amz-content-sha256;x-amz-date";
    assert_eq!(request.method, "PUT");
    assert!(!request.target.contains(['?', '%']));
    assert_eq!(request.header("content-type"), "application/octet-stream");
    assert_eq!(request.header("if-none-match"), "*");
    let digest = hex(Sha256::digest(&request.body));
    assert_eq!(request.header("x-amz-content-sha256"), digest);
    let headers: String = SIGNED
        .split(';')
        .map(|name| format!("{name}:{}\n", request.header(name)))
        .collect();
    let canonical = format!("PUT\n{}\n\n{headers}\n{SIGNED}\n{digest}", request.target);
    let time = request.header("x-amz-date");
    assert_eq!(time.len(), 16);
    let date = &time[..8];
    let scope = format!("{date}/test-region-1/s3/aws4_request");
    let hash = hex(Sha256::digest(canonical));
    let to_sign = format!("AWS4-HMAC-SHA256\n{time}\n{scope}\n{hash}");
    let mut key = format!("AWS4{SECRET_KEY}").into_bytes();
    for part in [date, "test-region-1", "s3", "aws4_request"] {
        key = hmac(&key, part);
    }
    let signature = hex(hmac(&key, &to_sign));
    let expected = format!(
        "AWS4-HMAC-SHA256 Credential={ACCESS_KEY}/{scope},SignedHeaders={SIGNED},Signature={signature}"
    );
    assert!(request.header("authorization") == expected, "signature mismatch");
}

#[test]
#[ignore = "run with `cargo xtask native-tests uploads`"]
fn s3_requests_carry_a_valid_signature_and_are_never_repeated() {
    let mut s = Session::new("s3");
    s.secrets = vec![ACCESS_KEY.into(), SECRET_KEY.into()];
    let mut count = 0;
    let server = Http::new(Some(&s.tls), move |request| {
        verify_signature(request);
        count += 1;
        let status = if count < 3 { 200 } else { 412 };
        Response::new(status, "text/plain", "").with("ETag", "\"synthetic-etag\"")
    });
    let profile = s.json(
        "profile.json",
        &json!({"endpoint":server.origin,"region":"test-region-1","bucket":"synthetic-bucket",
            "key_prefix":"fixture/~objects","credential":reference()}),
    );
    let before = read(&profile);
    let body = b"synthetic\0binary\xff\xfe\r\nS3 payload";
    let source = s.file("private-source.bin", body);
    let empty = s.file("empty.bin", b"");
    let target = s.ok(&[&"s3-credentials", &"target", &profile], b"");
    assert!(text(&target["target"]).starts_with("Screenshots/s3/https://127.0.0.1:"));
    s.remove_later(&[&"s3-credentials", &"remove", &profile]);
    let credentials = json!({"access_key_id":ACCESS_KEY,"secret_access_key":SECRET_KEY});
    let stored = s.ok(&[&"s3-credentials", &"store", &profile], credentials.to_string().as_bytes());
    assert_eq!(stored, json!({"stored":true,"profile_file_changed":false}));
    for (path, body) in [(&source, &body[..]), (&empty, b"")] {
        let result = s.ok(&[&"s3-upload", &profile, path], b"");
        let request = server.last();
        let key = request.target.strip_prefix("/synthetic-bucket/").unwrap();
        assert_eq!(request.body, body);
        assert_eq!(
            result,
            json!({"bucket":"synthetic-bucket","key":key,"etag":"\"synthetic-etag\""})
        );
        let name = key.strip_prefix("fixture/~objects/").unwrap().strip_suffix(".bin").unwrap();
        uuid::Uuid::parse_str(name).unwrap();
    }
    s.refused(&[&"s3-upload", &profile, &source], "412");
    let targets: std::collections::BTreeSet<_> =
        server.requests().into_iter().map(|request| request.target).collect();
    assert_eq!((targets.len(), server.requests().len()), (3, 3));
    let removed = s.ok(&[&"s3-credentials", &"remove", &profile], b"");
    assert_eq!(removed, json!({"removed":true,"profile_file_changed":false}));
    s.refused(&[&"s3-upload", &profile, &source], "credential");
    assert_eq!(server.requests().len(), 3);
    server.finish();
    assert!(read(&profile) == before && read(&source) == body);
    s.f.no_user_state();
}

fn decode(value: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = value.as_bytes();
    while let [first, tail @ ..] = rest {
        (rest, _) = match first {
            b'%' => {
                let digits = std::str::from_utf8(&tail[..2]).unwrap();
                (&tail[2..], bytes.push(u8::from_str_radix(digits, 16).unwrap()))
            }
            b'+' => (tail, bytes.push(b' ')),
            other => (tail, bytes.push(*other)),
        };
    }
    String::from_utf8(bytes).unwrap()
}
fn form(value: &str) -> HashMap<String, String> {
    let mut fields = HashMap::new();
    for pair in value.split('&').filter(|pair| !pair.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        assert!(fields.insert(decode(name), decode(value)).is_none());
    }
    fields
}

/// One identity provider for the browser and the device flow.
#[derive(Default)]
struct Identity {
    challenge: String,
    redirect: String,
    access: String,
    /// Valid refresh token, and whether the next answer leaves out a new one.
    refresh: String,
    omit_refresh: bool,
    device_polls: usize,
}

impl Identity {
    fn token(&mut self, rotate: bool) -> Response {
        self.access = format!("synthetic-access-{}", uuid::Uuid::new_v4());
        let mut value = json!({"access_token":self.access,"token_type":"Bearer","expires_in":3600});
        if rotate {
            self.refresh = format!("synthetic-refresh-{}", uuid::Uuid::new_v4());
            value["refresh_token"] = json!(self.refresh);
        }
        Response::json(200, &value)
    }
    fn answer(&mut self, request: &Request) -> Response {
        if request.path() == "/upload" {
            assert!(request.header("authorization") == format!("Bearer {}", self.access));
            let body = b"synthetic oauth upload\0\xff";
            assert!(request.body.windows(body.len()).any(|window| window == body));
            return Response::json(200, &json!({"url":"https://example.invalid/shared"}));
        }
        if request.path() == "/authorize" {
            let query = form(request.target.split_once('?').unwrap().1);
            assert_eq!(query["response_type"], "code");
            assert_eq!(query["code_challenge_method"], "S256");
            assert_eq!(query["client_id"], "synthetic-client");
            let port = query["redirect_uri"].strip_prefix("http://127.0.0.1:").unwrap();
            assert!(port.ends_with("/oauth/callback"));
            self.challenge = query["code_challenge"].clone();
            self.redirect = query["redirect_uri"].clone();
            let callback = format!("{}?code=synthetic-code&state={}", self.redirect, query["state"]);
            return Response::new(302, "text/plain", "").with("Location", callback);
        }
        assert_eq!(request.method, "POST");
        assert_eq!(request.header("content-type"), "application/x-www-form-urlencoded");
        let fields = form(std::str::from_utf8(&request.body).unwrap());
        assert_eq!(fields["client_id"], "synthetic-client");
        if request.path() == "/device" {
            return Response::json(
                200,
                &json!({"device_code":"synthetic-device-secret","user_code":"SYNTHETIC-CODE",
                    "verification_uri":format!("http://{}/verify", request.header("host")),
                    "expires_in":180,"interval":1}),
            );
        }
        assert_eq!(request.path(), "/token");
        match fields["grant_type"].as_str() {
            "authorization_code" => {
                let verifier = Sha256::digest(&fields["code_verifier"]);
                assert_eq!(URL_SAFE_NO_PAD.encode(verifier), self.challenge);
                assert_eq!(fields["redirect_uri"], self.redirect);
                assert_eq!(fields["code"], "synthetic-code");
                self.challenge.clear();
                self.token(true)
            }
            "refresh_token" => {
                assert!(fields["refresh_token"] == self.refresh, "old refresh token was used");
                let rotate = !std::mem::replace(&mut self.omit_refresh, true);
                self.token(rotate)
            }
            "urn:ietf:params:oauth:grant-type:device_code" => {
                assert_eq!(fields["device_code"], "synthetic-device-secret");
                self.device_polls += 1;
                match self.device_polls {
                    1 => Response::json(400, &json!({"error":"authorization_pending"})),
                    2 => Response::json(400, &json!({"error":"slow_down"})),
                    _ => self.token(true),
                }
            }
            other => panic!("Unknown grant {other}"),
        }
    }
}

/// Plain loopback GET, standing in for the user's browser. Returns status and location.
fn browse(url: &str) -> (u16, Option<String>) {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_once('/').unwrap();
    assert!(host.starts_with("127.0.0.1:"));
    let mut stream = std::net::TcpStream::connect(host).unwrap();
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let status = answer.split(' ').nth(1).unwrap().parse().unwrap();
    let location = answer.lines().find_map(|line| line.strip_prefix("Location: "));
    (status, location.map(str::to_owned))
}

fn login(s: &Session, profile: &Path, device: bool) {
    let mut child = s
        .command()
        .args(["oauth", "login"])
        .arg(profile)
        .arg("--allow-loopback-http")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut first = String::new();
    stdout.read_line(&mut first).unwrap();
    let event: Value = serde_json::from_str(&first).unwrap();
    if device {
        assert_eq!(event["type"], "device_authorization");
        assert_eq!(event["user_code"], "SYNTHETIC-CODE");
    } else {
        assert_eq!(event["type"], "authorization");
        let (status, callback) = browse(text(&event["url"]));
        let callback = callback.unwrap();
        assert_eq!(status, 302);
        let forged = format!("{}&state=wrong", callback.split_once("&state=").unwrap().0);
        assert_eq!(browse(&forged).0, 400);
        assert_eq!(browse(&callback).0, 200);
    }
    let mut rest = Vec::new();
    stdout.read_to_end(&mut rest).unwrap();
    let mut output = child.wait_with_output().unwrap();
    output.stdout = rest;
    s.check_secrets(&output);
    let last = success(output).pop().unwrap();
    assert_eq!(last["type"], "complete");
    assert_eq!(last["result"]["access_stored"], true);
}

#[test]
#[ignore = "run with `cargo xtask native-tests uploads`"]
fn oauth_browser_and_device_logins_refresh_and_upload_until_removed() {
    let source_bytes = b"synthetic oauth upload\0\xff";
    let mut s = Session::new("oauth");
    s.secrets = ["synthetic-access-", "synthetic-refresh-", "synthetic-device-secret"]
        .map(str::to_owned)
        .to_vec();
    let source = s.file("input.bin", source_bytes);
    for device in [false, true] {
        let identity = std::sync::Arc::new(std::sync::Mutex::new(Identity::default()));
        let handler = |identity: std::sync::Arc<std::sync::Mutex<Identity>>| {
            move |request: &Request| identity.lock().unwrap().answer(request)
        };
        let browser = Http::new(None, handler(identity.clone()));
        let api = Http::new(Some(&s.tls), handler(identity.clone()));
        let credential = reference();
        let destination = s.json(
            &format!("destination-{device}.json"),
            &json!({"url":format!("{}/upload", api.origin),"method":"POST","field":"file",
                "json_pointer":"/url","credential":credential,"authentication":"bearer"}),
        );
        let mut value = json!({"version":1,"client_id":"synthetic-client",
            "token_endpoint":format!("{}/token", api.origin),"scopes":["upload","offline_access"],
            "credential":credential,"upload_destination":destination.to_str().unwrap()});
        if device {
            value["flow"] = json!("device_code");
            value["device_authorization_endpoint"] = json!(format!("{}/device", browser.origin));
        } else {
            value["flow"] = json!("authorization_code");
            value["authorization_endpoint"] = json!(format!("{}/authorize", browser.origin));
        }
        let profile = s.json(&format!("profile-{device}.json"), &value);
        // Plain HTTP on loopback needs the explicit flag.
        s.refused(&[&"oauth", &"target", &profile], "");
        let flag = "--allow-loopback-http";
        s.remove_later(&[&"oauth", &"remove", &profile, &flag]);
        login(&s, &profile, device);
        for _ in 0..3 {
            let outcome = s.ok(&[&"oauth", &"refresh", &profile, &flag], b"");
            assert_eq!(outcome["result"]["access_stored"], true);
            assert_eq!(outcome["result"]["refresh_available"], true);
        }
        s.ok(&[&"upload-file", &destination, &source], b"");
        s.ok(&[&"oauth", &"remove", &profile, &flag], b"");
        s.refused(&[&"oauth", &"refresh", &profile, &flag], "");
        s.refused(&[&"upload-file", &destination, &source], "");
        let uploads = api.requests().iter().filter(|request| request.path() == "/upload").count();
        assert_eq!(uploads, 1);
        assert_eq!(identity.lock().unwrap().device_polls, if device { 3 } else { 0 });
        browser.finish();
        api.finish();
    }
    assert_eq!(read(&source), source_bytes);
    s.f.no_user_state();
}

#[test]
#[ignore = "run with `cargo xtask native-tests uploads`"]
fn ftp_and_ftps_uploads_are_exact_and_refuse_unsafe_profiles() {
    let mut s = Session::new("ftp");
    s.secrets = vec![Ftp::PASSWORD.into()];
    let body = b"synthetic provider source\0\xff\r\n";
    let source = s.file("source.bin", body);
    let empty = s.file("empty.bin", b"");
    for secure in [false, true] {
        let server = Ftp::new(secure.then_some(&s.tls));
        let mut value = json!({"version":1,"protocol":if secure {"ftps"} else {"ftp"},
            "host":"127.0.0.1","port":server.port,"remote_directory":"/uploads",
            "credential":reference(),"public_base":"https://example.invalid/uploads/"});
        let safety = if secure { "ca_file" } else { "allow_plaintext" };
        value[safety] = if secure { json!(s.tls.certificate.to_str().unwrap()) } else { json!(true) };
        let profile = s.json(&format!("{secure}.json"), &value);
        s.remove_later(&[&"provider-credentials", &"remove", &profile]);
        let account = json!({"kind":"password","username":Ftp::USER,"password":Ftp::PASSWORD});
        s.ok(&[&"provider-credentials", &"store", &profile], account.to_string().as_bytes());
        for (path, body) in [(&source, &body[..]), (&empty, b"")] {
            let result = s.ok(&[&"provider-upload", &profile, path], b"");
            let name = text(&result["key"]).rsplit('/').next().unwrap();
            assert_eq!(server.files()[name], body);
            assert_eq!(result["bytes"], body.len());
            assert_eq!(result["url"], format!("https://example.invalid/uploads/{name}"));
        }
        value.as_object_mut().unwrap().remove(safety);
        let unsafe_profile = s.json(&format!("{secure}-unsafe.json"), &value);
        s.refused(&[&"provider-upload", &unsafe_profile, &source], "");
        assert_eq!(server.files().len(), 2);
        if secure {
            task_uploads_only_redacted_pixels(&s, &profile, &server);
        }
        server.finish();
    }
    assert_eq!(read(&source), body);
    s.f.no_user_state();
}

fn task_uploads_only_redacted_pixels(s: &Session, profile: &Path, server: &Ftp) {
    let image = s.f.path("task-source.png");
    let color = |x: u32, y: u32| image::Rgba([x as u8 * 50, y as u8 * 70, 13, 255]);
    let mut pixels = image::RgbaImage::from_fn(4, 3, color);
    pixels.save(&image).unwrap();
    let original = read(&image);
    let steps = json!([{"op":"redact","x":1,"y":1,"width":2,"height":1}]);
    let recipe = s.json("redaction.json", &json!({"version":1,"steps":steps}));
    let (saved, qr) = (s.f.path("final.png"), s.f.path("share.png"));
    let task = s.json(
        "task.json",
        &json!({"version":1,"source":{"type":"file","path":image},"recipe":recipe,"actions":[
            {"type":"save","path":saved},{"type":"provider_upload","profile":profile},
            {"type":"link","format":"markdown","label":"Redacted"},{"type":"qr","path":qr}]}),
    );
    let events = success(s.run(&[&"task", &"run", &task], b""));
    assert_eq!(events.last().unwrap()["type"], "complete");
    let upload = &events[1]["result"]["upload"];
    let name = text(&upload["key"]).rsplit('/').next().unwrap();
    assert_eq!(server.files()[name], read(&saved));
    for x in [1, 2] {
        pixels.put_pixel(x, 1, image::Rgba([0, 0, 0, 255]));
    }
    assert_eq!(image::open(&saved).unwrap().into_rgba8(), pixels);
    assert_eq!(read(&image), original);
    let scanned = s.ok(&[&"qr", &"scan", &qr], b"");
    assert_eq!(scanned["codes"].as_array().unwrap().len(), 1);
    assert_eq!(scanned["codes"][0]["text"], upload["url"]);
}

/// Parts of a multipart body: name to file name and bytes.
fn multipart(request: &Request) -> BTreeMap<String, (Option<String>, Vec<u8>)> {
    let kind = request.header("content-type");
    let boundary = kind.strip_prefix("multipart/form-data; boundary=").unwrap();
    let boundary = format!("--{}", boundary.trim_matches('"')).into_bytes();
    let find = |bytes: &[u8], needle: &[u8]| {
        bytes.windows(needle.len()).position(|window| window == needle)
    };
    let mut parts = BTreeMap::new();
    let mut rest = &request.body[..];
    while let Some(start) = find(rest, &boundary) {
        rest = &rest[start + boundary.len()..];
        let Some(end) = find(rest, &boundary) else { break };
        let part = rest[..end].strip_prefix(b"\r\n").unwrap().strip_suffix(b"\r\n").unwrap();
        let split = find(part, b"\r\n\r\n").unwrap();
        let head = std::str::from_utf8(&part[..split]).unwrap();
        let field = |name: &str| {
            let (_, value) = head.split_once(&format!("; {name}=\""))?;
            Some(value.split('"').next().unwrap().to_owned())
        };
        let value = (field("filename"), part[split + 4..].to_vec());
        assert!(parts.insert(field("name").unwrap(), value).is_none());
    }
    parts
}

struct Sharex {
    s: Session,
    server: Http,
    options: PathBuf,
}

impl Sharex {
    fn profile(&self, name: &str, path: &str, extra: Value) -> PathBuf {
        let mut value = json!({"Version":"17.0.0","Name":"Synthetic fixture",
            "DestinationType":"FileUploader","RequestMethod":"POST",
            "RequestURL":format!("{}{path}", self.server.origin),"Body":"Binary",
            "FileFormName":"file","URL":"{json:files[?(@.id == 2)].url}",
            "ThumbnailURL":"{json:thumbnail}","DeletionURL":"{json:deletion}"});
        for (name, field) in extra.as_object().unwrap() {
            value[name] = field.clone();
        }
        self.s.json(&format!("{name}.sxcu"), &value)
    }
    fn output(&self, kind: &str, profile: &Path, item: &Path) -> Output {
        self.s.run(&[&"sharex", &kind, &profile, &item, &"--options", &self.options], b"")
    }
    #[track_caller]
    fn upload(&self, kind: &str, profile: &Path, item: &Path) -> (Value, Request) {
        let result = success(self.output(kind, profile, item)).pop().unwrap();
        assert_eq!(result["success"], true);
        (result, self.server.last())
    }
}

fn sharex_answer(token: &str, request: &Request) -> Response {
    if request.path().starts_with("/auth") {
        assert!(request.header("authorization") == format!("Bearer {token}"));
    }
    let link = |name: &str| format!("https://example.invalid/{name}");
    let response = match request.path() {
        "/error" => Response::json(422, &json!({"message":format!("denied {token}")})),
        "/reflect" => {
            let secret = request.header("x-auth");
            Response::json(422, &json!({"message":format!("denied {secret}")}))
        }
        "/plain" => Response::new(200, "text/plain", link("raw")),
        "/xml" => {
            let body = format!("<links><link type='public'>{}</link></links>", link("xml"));
            Response::new(200, "application/xml", body)
        }
        "/regex" => {
            let body = format!("prefix href=\"{}\" suffix", link("regex"));
            Response::new(200, "text/plain", body)
        }
        "/no-link" => Response::new(200, "text/plain", "acknowledged"),
        _ => Response::json(
            200,
            &json!({"files":[{"id":1,"url":link("private")},{"id":2,"url":link("public")}],
                "thumbnail":link("thumb"),"deletion":link("delete")}),
        ),
    };
    response.with("X-Public-Link", link("header"))
}

#[test]
#[ignore = "run with `cargo xtask native-tests uploads`"]
fn sharex_profiles_send_every_body_kind_and_never_reveal_the_token() {
    let token = format!("synthetic-sxcu-token-{}", uuid::Uuid::new_v4());
    let mut s = Session::new("sxcu");
    let expected = token.clone();
    let server = Http::new(Some(&s.tls), move |request| sharex_answer(&expected, request));
    let other = Http::new(Some(&s.tls), |_| panic!("the token's origin was changed"));
    s.secrets = vec![token.clone(), "synthetic-header-secret".into()];
    let native = s.json(
        "native.json",
        &json!({"url":format!("{}/native", server.origin),"method":"POST","field":"file",
            "json_pointer":"/url","credential":reference(),"authentication":"bearer"}),
    );
    s.remove_later(&[&"credentials", &"remove", &native]);
    s.ok(&[&"credentials", &"store", &native], token.as_bytes());
    let options = s.json(
        "options.json",
        &json!({"version":1,"filename":"public file.bin","credential_profile":native,
            "answers":{"Headers.X-Variant#0":"beta","Arguments.caption#0":"caption"},
            "name_values":{"now":"2026-11-15T12:34:56"}}),
    );
    let binary = b"synthetic unchanged binary\0\xff\r\n";
    let source = s.file("private-original-name.bin", binary);
    let words = "synthetic \"text\" & <xml>\n";
    let note = s.file("text.txt", words.as_bytes());
    let url = s.file("url.txt", b"https://example.invalid/original?q=a+b\n");
    let x = Sharex { s, server, options };

    for method in ["GET", "POST", "PUT", "PATCH", "DELETE"] {
        let profile = x.profile("method", "/auth", json!({"RequestMethod":method}));
        let (result, request) = x.upload("file", &profile, &source);
        assert_eq!((request.method.as_str(), &request.body[..]), (method, &binary[..]));
        assert_eq!(result["url"], "https://example.invalid/public");
        assert_eq!(result["thumbnail"], "https://example.invalid/thumb");
        assert_eq!(result["deletion"], "https://example.invalid/delete");
    }
    let profile = x.profile(
        "multipart",
        "/auth/{filename}?q=old&empty",
        json!({"Body":"MultipartFormData","Parameters":{"q":"overridden","filename":"{filename}"},
            "Headers":{"X-Variant":"{select:alpha|beta}"},
            "Arguments":{"caption":"{inputbox:Caption|default}","date":"%y-%mo-%d"}}),
    );
    let (_, request) = x.upload("file", &profile, &source);
    let parts = multipart(&request);
    assert_eq!(parts["file"], (Some("public file.bin".into()), binary.to_vec()));
    assert_eq!(parts["caption"].1, b"caption");
    assert_eq!(parts["date"].1, b"2026-11-15");
    assert_eq!(request.header("x-variant"), "beta");
    let query = form(request.target.split_once('?').unwrap().1);
    let query: BTreeMap<_, _> = query.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let expected = [("empty", ""), ("filename", "public file.bin"), ("q", "overridden")];
    assert_eq!(query, expected.into());

    for body in ["None", "MultipartFormData", "FormURLEncoded", "JSON", "XML", "Binary"] {
        let mut extra = json!({"Body":body,"DestinationType":"TextUploader","FileFormName":"",
            "Arguments":{"value":"{input}"}});
        match body {
            "JSON" => extra["Data"] = json!("{\"text\":\"{input}\"}"),
            "XML" => extra["Data"] = json!("<text>{input}</text>"),
            _ => {}
        }
        let profile = x.profile("text", "/auth", extra);
        let (_, request) = x.upload("text", &profile, &note);
        let sent = String::from_utf8(request.body.clone()).unwrap();
        match body {
            "None" => assert!(sent.is_empty()),
            "MultipartFormData" => assert_eq!(multipart(&request)["value"].1, words.as_bytes()),
            "FormURLEncoded" => assert_eq!(form(&sent)["value"], words),
            "JSON" => assert_eq!(
                serde_json::from_str::<Value>(&sent).unwrap(),
                json!({"text":words})
            ),
            "XML" => {
                assert!(sent.contains("&amp; &lt;xml") && !sent.contains("<xml>"), "{sent}");
            }
            _ => assert_eq!(sent, words),
        }
    }

    let none = json!({"ThumbnailURL":"","DeletionURL":""});
    let responses = [
        ("/xml", "{xml:/links/link[@type='public']}", "xml"),
        ("/regex", "{regex:(?<=href=\").+(?=\")}", "regex"),
        ("/auth", "{header:X-Public-Link}", "header"),
        ("/plain", "", "raw"),
    ];
    for (path, template, name) in responses {
        let mut extra = none.clone();
        extra["URL"] = json!(template);
        let (result, _) = x.upload("file", &x.profile("response", path, extra), &source);
        assert_eq!(result["url"], format!("https://example.invalid/{name}"));
    }
    for (kind, destination, path, link) in [
        ("url", "URLShortener", "/plain?target={input}", json!("https://example.invalid/raw")),
        ("url-sharing", "URLSharingService", "/no-link", Value::Null),
    ] {
        let mut extra = none.clone();
        extra["URL"] = json!("");
        extra["Body"] = json!("None");
        extra["DestinationType"] = json!(destination);
        let (result, _) = x.upload(kind, &x.profile("url", path, extra), &url);
        assert_eq!(result["url"], link);
    }

    // A server that repeats a secret in its answer must not make the CLI print it.
    let message = json!({"ErrorMessage":"{json:message}"});
    let reflected = json!({"ErrorMessage":"{json:message}",
        "Headers":{"X-Auth":"synthetic-header-secret"}});
    for (path, extra) in [("/error", message), ("/reflect", reflected)] {
        let output = x.output("file", &x.profile("error", path, extra), &source);
        assert!(!output.status.success());
        let result = support::json_lines(&output).pop().unwrap();
        assert_eq!(result["error_message"], "denied [redacted]");
    }

    // Refused before any request: a missing answer and a token for another origin.
    let sent = x.server.requests().len();
    let empty = x.s.json("no-answers.json", &json!({"version":1}));
    let profile = x.s.f.path("multipart.sxcu");
    x.s.refused(&[&"sharex", &"file", &profile, &source, &"--options", &empty], "answer");
    let wrong = json!({"RequestURL":format!("{}/auth", other.origin)});
    let profile = x.profile("other-origin", "", wrong);
    x.s.refused(&[&"sharex", &"file", &profile, &source, &"--options", &x.options], "origin");
    assert_eq!(x.server.requests().len(), sent);
    assert!(other.requests().is_empty());
    other.finish();
    x.server.finish();
    assert_eq!(read(&source), binary);
    x.s.f.no_user_state();
}
