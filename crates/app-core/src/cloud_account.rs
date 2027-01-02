//! Shotlet Cloud: sign-in through the browser, what the account allows, and signing out. Runs
//! only when the settings ask for it; the token stays in the system's credential store.
use crate::{
    UploadAuthentication, UploadDestination,
    oauth_provider::{CallbackDenied, active, await_code, challenge, random},
};
use anyhow::{Context, Result, bail, ensure};
use reqwest::{Method, Url, header::HeaderValue};
use serde::Deserialize;
use std::{
    net::{Ipv4Addr, TcpListener},
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

/// A build for another server sets its address.
const ADDRESS: &str = match option_env!("SHOTLET_CLOUD_URL") {
    Some(own) => own,
    None => "https://shotlet.me",
};
const CREDENTIAL: &str = "cloud";
/// Long enough to create an account and to wait for the code in the mail.
const SIGN_IN_LIMIT: Duration = Duration::from_secs(600);
const MAX_ANSWER_BYTES: usize = 64 * 1024;

type Check<'a> = &'a dyn Fn() -> Result<()>;

/// What the user can do about an answer of the cloud, where there is something.
pub(crate) fn refusal(status: u16) -> Option<&'static str> {
    Some(match status {
        401 => "You are signed out of Shotlet Cloud. Sign in again in the upload settings.",
        402 => "Your Shotlet Cloud account has no active plan",
        413 => "This file is larger than your Shotlet Cloud plan allows",
        415 => "Shotlet Cloud does not take this kind of file",
        429 => "Too many requests to Shotlet Cloud. Try again in a moment.",
        507 => "Your Shotlet Cloud storage is full",
        _ => return None,
    })
}

struct Cloud {
    base: Url,
    runtime: tokio::runtime::Runtime,
    client: reqwest::Client,
}

impl Cloud {
    fn new(base: Url) -> Result<Self> {
        let system = match std::env::consts::OS {
            "windows" => "Windows",
            "macos" => "Mac OS X",
            _ => "Linux",
        };
        Ok(Self {
            base,
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .max_blocking_threads(1)
                .build()?,
            client: crate::network::through_proxy(reqwest::Client::builder())?
                // Names the session in the list on the website.
                .user_agent(format!("Shotlet/{} ({system})", env!("CARGO_PKG_VERSION")))
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(5))
                .timeout(Duration::from_secs(20))
                .pool_max_idle_per_host(0)
                .build()?,
        })
    }

    /// Status and body of one request; nothing of it is logged.
    fn call(
        &self,
        method: Method,
        path: &str,
        login: Option<&HeaderValue>,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Zeroizing<Vec<u8>>)> {
        let mut request = self.client.request(method, self.base.join(path)?);
        if let Some(login) = login {
            request = request.header(reqwest::header::AUTHORIZATION, login.clone());
        }
        if let Some(body) = body {
            request = request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(body);
        }
        self.runtime.block_on(async {
            let mut response = request
                .send()
                .await
                .map_err(|error| error.without_url())
                .context("Shotlet Cloud did not answer")?;
            let mut bytes = Zeroizing::new(Vec::new());
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|error| error.without_url())?
            {
                ensure!(
                    bytes.len() + chunk.len() <= MAX_ANSWER_BYTES,
                    "The cloud answer is too long"
                );
                bytes.extend_from_slice(&chunk);
            }
            Ok((response.status().as_u16(), bytes))
        })
    }

    /// Whether the session no longer exists on the server.
    fn end_session(&self, login: &HeaderValue) -> bool {
        self.call(Method::POST, "/v1/auth/logout", Some(login), None)
            .is_ok_and(|(status, _)| matches!(status, 200..=299 | 401))
    }

    fn limits(&self, login: &HeaderValue) -> Result<(Limits, u64)> {
        let (status, body) = self.call(Method::GET, "/v1/account", Some(login), None)?;
        ensure!(status == 200, "Shotlet Cloud refused the request (HTTP {status})");
        let answer: Answer =
            serde_json::from_slice(&body).context("The cloud answer is not valid")?;
        let plan = answer.subscription.context("This account has no plan")?;
        Ok((plan.limits, answer.usage.used_bytes))
    }

    fn account(&self, login: &HeaderValue) -> Result<CloudAccount> {
        let (status, body) = self.call(Method::GET, "/v1/account", Some(login), None)?;
        if let Some(reason) = refusal(status) {
            bail!(reason);
        }
        ensure!(status == 200, "Shotlet Cloud refused the request (HTTP {status})");
        let answer: Answer =
            serde_json::from_slice(&body).context("The cloud answer is not valid")?;
        let (plan, quota_bytes) = answer
            .subscription
            .map(|plan| (plan.plan_name, plan.limits.storage_quota_bytes))
            .unzip();
        Ok(CloudAccount {
            email: answer.email.into(),
            plan: plan.map(Into::into),
            used_bytes: answer.usage.used_bytes,
            quota_bytes: quota_bytes.unwrap_or(0),
            can_upload: answer.can_upload,
        })
    }
}

/// Below this the upload itself finds out as fast as a question would.
const ASK_FROM_BYTES: u64 = 8 * 1000 * 1000;

/// Asks before a large upload whether the plan has room for it. Without an answer the upload
/// decides.
pub(crate) fn check_room(
    uploads: &Url,
    login: &HeaderValue,
    extension: &str,
    length: u64,
) -> Result<()> {
    use crate::storage_target::{CloudKind, cloud_kind};
    if length < ASK_FROM_BYTES {
        return Ok(());
    }
    let Ok((limits, used)) = Cloud::new(uploads.clone()).and_then(|cloud| cloud.limits(login))
    else {
        return Ok(());
    };
    let most = match cloud_kind(extension) {
        Some(CloudKind::Image) => limits.max_image_bytes,
        _ => limits.max_video_bytes,
    };
    let refused = if length > most {
        413
    } else if used.saturating_add(length) > limits.storage_quota_bytes {
        507
    } else {
        return Ok(());
    };
    bail!(refusal(refused).unwrap_or("Shotlet Cloud does not take this file"))
}

/// Deletes one file of the signed-in account. `false`: this account has no such file.
pub(crate) fn delete_file(destination: &UploadDestination, id: &str) -> Result<bool> {
    let id: uuid::Uuid = id.parse().context("This upload has no valid name")?;
    let login = stored_login(destination)?;
    let (status, _) = Cloud::new(Url::parse(&destination.origin())?)?.call(
        Method::DELETE,
        &format!("/v1/files/{id}"),
        Some(&login),
        None,
    )?;
    if status == 404 {
        return Ok(false);
    }
    if let Some(reason) = refusal(status) {
        bail!(reason);
    }
    ensure!(
        (200..=299).contains(&status),
        "Shotlet Cloud refused the request (HTTP {status})"
    );
    Ok(true)
}

/// The stored login of a cloud destination.
fn stored_login(destination: &UploadDestination) -> Result<HeaderValue> {
    let target = destination
        .credential_target()
        .context("This cloud destination has no login")?;
    crate::upload::stored_credential(
        &target,
        UploadAuthentication::Bearer,
        &crate::UploadCancellation::default(),
    )
}

#[derive(Deserialize)]
struct Answer {
    email: String,
    subscription: Option<Plan>,
    usage: Usage,
    can_upload: bool,
}
#[derive(Deserialize)]
struct Plan {
    plan_name: String,
    limits: Limits,
}
#[derive(Deserialize)]
struct Limits {
    storage_quota_bytes: u64,
    max_image_bytes: u64,
    max_video_bytes: u64,
}
#[derive(Deserialize)]
struct Usage {
    used_bytes: u64,
}

pub struct CloudAccount {
    pub email: Box<str>,
    pub plan: Option<Box<str>>,
    pub used_bytes: u64,
    pub quota_bytes: u64,
    pub can_upload: bool,
}

impl CloudAccount {
    /// Asks the server once. Call on a worker.
    pub fn load(destination: &UploadDestination) -> Result<Self> {
        let login = stored_login(destination)?;
        Cloud::new(Url::parse(&destination.origin())?)?.account(&login)
    }

    /// Ends the session and removes the login from this computer. Returns whether the server
    /// took part; without it the session stays in the list on the website. Call on a worker.
    pub fn sign_out(destination: UploadDestination) -> Result<bool> {
        let origin = Url::parse(&destination.origin())?;
        let ended = stored_login(&destination)
            .and_then(|login| Ok(Cloud::new(origin)?.end_session(&login)))
            .unwrap_or(false);
        destination.detach_credential()?;
        Ok(ended)
    }
}

/// One sign-in: the browser shows the website, which sends its answer back to this computer.
pub struct CloudSignIn {
    base: Url,
    listener: TcpListener,
    host: String,
    verifier: Zeroizing<String>,
    state: Zeroizing<String>,
    url: String,
}

impl CloudSignIn {
    /// Contacts nobody; the caller opens [`Self::url`] in the browser.
    pub fn start() -> Result<Self> {
        Self::start_at(Url::parse(ADDRESS).context("Invalid address of Shotlet Cloud")?)
    }

    fn start_at(base: Url) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .context("The local address for the sign-in is in use")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let (verifier, state) = (Zeroizing::new(random()), Zeroizing::new(random()));
        let mut url = base.join("/connect")?;
        url.query_pairs_mut()
            .append_pair("port", &port.to_string())
            .append_pair("state", &state)
            .append_pair("challenge", &challenge(&verifier));
        Ok(Self {
            base,
            listener,
            host: format!("127.0.0.1:{port}"),
            verifier,
            state,
            url: url.into(),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits up to ten minutes, then stores the login. Call on a worker.
    pub fn finish(self, check: Check<'_>) -> Result<UploadDestination> {
        let cloud = Cloud::new(self.base.clone())?;
        let token = self.exchange(&cloud, check)?;
        let destination = UploadDestination::cloud(self.base.as_str())?;
        // The login it replaces would otherwise stay valid on the server.
        let before = destination
            .clone()
            .with_authentication(CREDENTIAL.into(), UploadAuthentication::Bearer)
            .and_then(|destination| stored_login(&destination));
        let destination = destination.attach_credential(
            CREDENTIAL.into(),
            UploadAuthentication::Bearer,
            String::new(),
            token,
        )?;
        if let Ok(login) = before {
            cloud.end_session(&login);
        }
        Ok(destination)
    }

    fn exchange(&self, cloud: &Cloud, check: Check<'_>) -> Result<String> {
        let deadline = Instant::now() + SIGN_IN_LIMIT;
        let code = await_code(
            &self.listener,
            &self.host,
            &self.state,
            None,
            true,
            deadline,
            check,
        )
        .map_err(|error| {
            if error.is::<CallbackDenied>() {
                anyhow::anyhow!("The sign-in was canceled")
            } else if Instant::now() >= deadline {
                anyhow::anyhow!("The sign-in took too long. Try again.")
            } else {
                error
            }
        })?;
        active(check, deadline)?;
        let body = serde_json::to_vec(&serde_json::json!({
            "code": code.as_str(),
            "verifier": self.verifier.as_str(),
        }))?;
        let (status, body) =
            cloud.call(Method::POST, "/v1/auth/app/token", None, Some(body))?;
        ensure!(status != 410, "The sign-in has expired. Try again.");
        ensure!(status == 200, "Shotlet Cloud refused the sign-in (HTTP {status})");
        #[derive(Deserialize)]
        struct Session {
            token: String,
        }
        let session: Session = serde_json::from_slice(&body)
            .map_err(|_| anyhow::anyhow!("The cloud answer is not valid"))?;
        Ok(session.token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// Answers one request per entry and returns what was asked.
    fn server(
        answers: Vec<(u16, &'static str)>,
    ) -> (Url, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = Url::parse(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let worker = std::thread::spawn(move || {
            answers
                .into_iter()
                .map(|(status, answer)| {
                    let mut stream = BufReader::new(listener.accept().unwrap().0);
                    let (mut head, mut length) = (String::new(), 0);
                    loop {
                        let mut line = String::new();
                        stream.read_line(&mut line).unwrap();
                        if line == "\r\n" {
                            break;
                        }
                        let line = line.to_ascii_lowercase();
                        if let Some(value) = line.strip_prefix("content-length:") {
                            length = value.trim().parse().unwrap();
                        }
                        head.push_str(&line);
                    }
                    let mut body = vec![0; length];
                    stream.read_exact(&mut body).unwrap();
                    write!(
                        stream.get_mut(),
                        "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                        answer.len()
                    )
                    .unwrap();
                    head + &String::from_utf8(body).unwrap()
                })
                .collect()
        });
        (base, worker)
    }

    fn browser(sign_in: &CloudSignIn, answer: &str) -> std::thread::JoinHandle<()> {
        let request = format!(
            "GET /oauth/callback?state={}&{answer} HTTP/1.1\r\nHost: {}\r\n\r\n",
            *sign_in.state, sign_in.host
        );
        let host = sign_in.host.clone();
        std::thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(host).unwrap();
            stream.write_all(request.as_bytes()).unwrap();
            let _ = stream.read_to_end(&mut Vec::new());
        })
    }

    #[test]
    fn a_sign_in_exchanges_the_code_of_the_browser_for_a_token() -> Result<()> {
        let (base, worker) = server(vec![(200, r#"{"token":"synthetic"}"#)]);
        let sign_in = CloudSignIn::start_at(base.clone())?;
        let url = Url::parse(sign_in.url())?;
        let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(url.path(), "/connect");
        assert_eq!(query["challenge"], challenge(&sign_in.verifier));
        assert!(!sign_in.url().contains(sign_in.verifier.as_str()));
        let opened = browser(&sign_in, "code=abc");
        let token = sign_in.exchange(&Cloud::new(base)?, &|| Ok(()))?;
        opened.join().unwrap();
        assert_eq!(token, "synthetic");
        let request = &worker.join().unwrap()[0];
        assert!(request.starts_with("post /v1/auth/app/token "), "{request}");
        assert!(request.contains("user-agent: shotlet/"));
        assert!(!request.contains("origin:"));
        assert!(request.contains(r#""code":"abc""#) && request.contains(&*sign_in.verifier));
        Ok(())
    }

    #[test]
    fn a_refused_expired_or_canceled_sign_in_says_so() -> Result<()> {
        let (base, worker) = server(vec![(410, "{}")]);
        let cloud = Cloud::new(base.clone())?;
        for (answer, expected) in [
            ("error=access_denied", "The sign-in was canceled"),
            ("code=abc", "The sign-in has expired. Try again."),
        ] {
            let sign_in = CloudSignIn::start_at(base.clone())?;
            let opened = browser(&sign_in, answer);
            let error = sign_in.exchange(&cloud, &|| Ok(())).unwrap_err();
            opened.join().unwrap();
            assert_eq!(error.to_string(), expected);
        }
        worker.join().unwrap();
        let sign_in = CloudSignIn::start_at(base)?;
        let error = sign_in.exchange(&cloud, &|| bail!("stop")).unwrap_err();
        assert_eq!(error.to_string(), "stop");
        Ok(())
    }

    #[test]
    fn the_account_is_read_and_its_session_ended() -> Result<()> {
        let (base, worker) = server(vec![
            (
                200,
                r#"{"id":"x","email":"a@example.invalid","status":"active","subscription":{"plan_id":"p","plan_name":"Plus","status":"active","limits":{"storage_quota_bytes":100,"max_image_bytes":1,"max_video_bytes":1}},"usage":{"used_bytes":7,"reserved_bytes":0},"can_upload":true}"#,
            ),
            (
                200,
                r#"{"email":"a@example.invalid","subscription":null,"usage":{"used_bytes":0},"can_upload":false}"#,
            ),
            (401, "{}"),
            (204, ""),
            (500, ""),
        ]);
        let cloud = Cloud::new(base)?;
        let login = HeaderValue::from_static("Bearer synthetic");
        let account = cloud.account(&login)?;
        assert_eq!(account.plan.as_deref(), Some("Plus"));
        assert_eq!((account.used_bytes, account.quota_bytes), (7, 100));
        assert!(account.can_upload);
        let account = cloud.account(&login)?;
        assert!(account.plan.is_none() && !account.can_upload);
        let error = cloud.account(&login).err().unwrap();
        assert_eq!(Some(error.to_string().as_str()), refusal(401));
        assert!(cloud.end_session(&login));
        assert!(!cloud.end_session(&login));
        let requests = worker.join().unwrap();
        assert!(requests[3].starts_with("post /v1/auth/logout "));
        assert!(requests.iter().all(|head| head.contains("authorization: bearer synthetic")));
        Ok(())
    }
}
