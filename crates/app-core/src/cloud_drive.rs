//! Google Drive, OneDrive and Dropbox: sign-in through the browser, upload and a link that
//! everyone who has it can open. Runs only for an explicit sign-in or upload.
use crate::oauth_provider::{Form, Http, LOGIN_LIMIT, active, await_code, challenge, random};
use crate::upload::upload_source::while_moving;
use anyhow::{Context, Result, ensure};
use reqwest::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, HeaderValue, LOCATION};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, TcpListener},
    sync::{Arc, Mutex, atomic::AtomicU64},
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

/// Dropbox takes at most 150 MB in one request; larger files go there in parts.
const DROPBOX_PART: u64 = 128 * 1024 * 1024;
const MAX_ANSWER_BYTES: usize = 64 * 1024;
/// Dropbox only accepts addresses that were registered with their port.
const DROPBOX_PORT: u16 = 47823;

type Check<'a> = &'a dyn Fn() -> Result<()>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DriveService {
    GoogleDrive,
    OneDrive,
    Dropbox,
}

/// Addresses of a service; tests use a server on this computer.
#[derive(Clone)]
struct Service {
    kind: DriveService,
    authorize: String,
    token: String,
    /// Start of the addresses for files and for everything else.
    content: String,
    api: String,
}

impl DriveService {
    /// What the app offers. The other services are complete but need an app registration first;
    /// adding them here is enough.
    pub const OFFERED: &[Self] = &[Self::Dropbox];

    pub fn label(self) -> &'static str {
        match self {
            Self::GoogleDrive => "Google Drive",
            Self::OneDrive => "OneDrive",
            Self::Dropbox => "Dropbox",
        }
    }

    /// The redirect address to enter when an app is registered; Google needs none.
    pub fn redirect_to_register(self) -> Option<String> {
        match self {
            Self::GoogleDrive => None,
            Self::OneDrive => Some("http://localhost/oauth/callback".into()),
            Self::Dropbox => Some(format!("http://localhost:{DROPBOX_PORT}/oauth/callback")),
        }
    }

    pub(crate) fn website(self) -> &'static str {
        match self {
            Self::GoogleDrive => "https://drive.google.com/",
            Self::OneDrive => "https://onedrive.live.com/",
            Self::Dropbox => "https://www.dropbox.com/",
        }
    }

    fn service(self) -> Service {
        let [authorize, token, content, api] = match self {
            Self::GoogleDrive => [
                "https://accounts.google.com/o/oauth2/v2/auth",
                "https://oauth2.googleapis.com/token",
                "https://www.googleapis.com/upload/drive/v3",
                "https://www.googleapis.com/drive/v3",
            ],
            Self::OneDrive => [
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                "https://graph.microsoft.com/v1.0",
                "https://graph.microsoft.com/v1.0",
            ],
            Self::Dropbox => [
                "https://www.dropbox.com/oauth2/authorize",
                "https://api.dropboxapi.com/oauth2/token",
                "https://content.dropboxapi.com/2",
                "https://api.dropboxapi.com/2",
            ],
        }
        .map(str::to_owned);
        Service {
            kind: self,
            authorize,
            token,
            content,
            api,
        }
    }

    /// Google: only files this app created. OneDrive has no smaller one that can share links.
    fn scopes(self) -> &'static str {
        match self {
            Self::GoogleDrive => "https://www.googleapis.com/auth/drive.file",
            Self::OneDrive => "Files.ReadWrite offline_access",
            Self::Dropbox => "files.content.write sharing.write",
        }
    }
}

/// One signed-in account; the login itself is in the credential store of the system.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DriveAccount {
    pub service: DriveService,
    pub client_id: String,
    /// Random, so that a second sign-in never replaces the login of another destination.
    account: String,
}

impl DriveAccount {
    fn new(service: DriveService, client_id: &str) -> Result<Self> {
        let account = Self {
            service,
            client_id: client_id.trim().into(),
            account: uuid::Uuid::new_v4().simple().to_string(),
        };
        account.validate()?;
        Ok(account)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            cfg!(test) || DriveService::OFFERED.contains(&self.service),
            "This cloud drive is not available"
        );
        ensure!(
            (1..=256).contains(&self.client_id.len())
                && self
                    .client_id
                    .bytes()
                    .all(|byte| (0x21..=0x7e).contains(&byte)),
            "Enter the client ID of your registered app"
        );
        ensure!(
            self.account.len() == 32
                && self
                    .account
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
            "Invalid account of a cloud drive"
        );
        Ok(())
    }

    /// Removes the login of this account from this computer. Call on a worker.
    pub fn sign_out(&self) -> Result<()> {
        // An access in memory would outlive the login otherwise.
        forget_access();
        crate::remove_provider_credentials(&self.credential()?)
    }

    fn credential(&self) -> Result<String> {
        let digest = Sha256::digest(serde_json::to_vec(self)?);
        let hash: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(format!("Screenshots/provider/oauth/{hash}/drive"))
    }
}

/// What the credential store keeps.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Login {
    version: u32,
    refresh_token: String,
    /// Google gives one to desktop apps too. It is no real secret there, but belongs to the login.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    client_secret: String,
}

impl Drop for Login {
    fn drop(&mut self) {
        self.refresh_token.zeroize();
        self.client_secret.zeroize();
    }
}

impl Login {
    fn save(&self, target: &str) -> Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(self)?);
        ensure!(
            bytes.len() <= 2560,
            "This login is too long for the credential store"
        );
        crate::save_provider_credentials(target, &bytes)
    }

    fn read(target: &str) -> Result<Self> {
        let bytes = crate::read_provider_credentials(target)
            .context("The login is missing. Set up the destination again.")?;
        let login: Self = serde_json::from_slice(&bytes)
            .map_err(|_| anyhow::anyhow!("The stored login is not valid. Sign in again."))?;
        ensure!(
            login.version == 1,
            "The stored login is from another version. Sign in again."
        );
        Ok(login)
    }
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    token_type: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

impl Drop for Tokens {
    fn drop(&mut self) {
        self.access_token.zeroize();
        if let Some(token) = &mut self.refresh_token {
            token.zeroize();
        }
    }
}

impl Tokens {
    fn decode(bytes: &[u8]) -> Result<Self> {
        let tokens: Self = serde_json::from_slice(bytes)
            .map_err(|_| anyhow::anyhow!("The answer to the sign-in is not valid"))?;
        let printable = |token: &str, most: usize| {
            (1..=most).contains(&token.len())
                && token.bytes().all(|byte| (0x21..=0x7e).contains(&byte))
        };
        ensure!(
            tokens.token_type.eq_ignore_ascii_case("bearer")
                && printable(&tokens.access_token, 16 * 1024)
                && tokens
                    .refresh_token
                    .as_deref()
                    .is_none_or(|token| printable(token, 2400)),
            "The answer to the sign-in is not valid"
        );
        Ok(tokens)
    }
}

/// The access of the last used account until shortly before it expires. Never on disk.
struct Access {
    target: String,
    token: Zeroizing<String>,
    until: Instant,
}
static ACCESS: Mutex<Option<Access>> = Mutex::new(None);

fn keep_access(slot: &mut Option<Access>, target: &str, tokens: &Tokens) {
    let seconds = tokens
        .expires_in
        .unwrap_or(0)
        .clamp(0, 24 * 60 * 60)
        .saturating_sub(120);
    *slot = Some(Access {
        target: target.into(),
        token: Zeroizing::new(tokens.access_token.clone()),
        until: Instant::now() + Duration::from_secs(seconds),
    });
}

/// A sign-in that waits for the browser. Dropping it closes the local address.
pub struct DriveSignIn {
    service: Service,
    account: DriveAccount,
    client_secret: Zeroizing<String>,
    listener: TcpListener,
    host: String,
    verifier: Zeroizing<String>,
    state: Zeroizing<String>,
    url: String,
}

impl DriveSignIn {
    /// Contacts nobody; the caller opens [`Self::url`] in the browser.
    pub fn start(service: DriveService, client_id: &str, client_secret: &str) -> Result<Self> {
        Self::start_with(service.service(), client_id, client_secret)
    }

    fn start_with(service: Service, client_id: &str, client_secret: &str) -> Result<Self> {
        let kind = service.kind;
        let account = DriveAccount::new(kind, client_id)?;
        let secret = client_secret.trim();
        ensure!(
            secret.len() <= 256 && secret.bytes().all(|byte| (0x21..=0x7e).contains(&byte)),
            "The client secret is not valid"
        );
        let port = if kind == DriveService::Dropbox {
            DROPBOX_PORT
        } else {
            0
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .context("The local address for the sign-in is in use")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let host = match kind {
            DriveService::GoogleDrive => format!("127.0.0.1:{port}"),
            _ => format!("localhost:{port}"),
        };
        let (verifier, state) = (Zeroizing::new(random()), Zeroizing::new(random()));
        let mut url = reqwest::Url::parse(&service.authorize)?;
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &account.client_id)
            .append_pair("redirect_uri", &format!("http://{host}/oauth/callback"))
            .append_pair("scope", kind.scopes())
            .append_pair("state", &state)
            .append_pair("code_challenge", &challenge(&verifier))
            .append_pair("code_challenge_method", "S256")
            .extend_pairs(match kind {
                // Both make sure that a refresh token comes with every sign-in.
                DriveService::GoogleDrive => {
                    &[("access_type", "offline"), ("prompt", "consent")][..]
                }
                DriveService::OneDrive => &[("prompt", "select_account")],
                DriveService::Dropbox => &[("token_access_type", "offline")],
            });
        Ok(Self {
            service,
            account,
            client_secret: Zeroizing::new(secret.into()),
            listener,
            host,
            verifier,
            state,
            url: url.into(),
        })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// Waits up to three minutes, then stores the login. Call on a worker.
    pub fn finish(self, check: Check<'_>) -> Result<DriveAccount> {
        let (account, login, tokens) = self.exchange(check)?;
        let target = account.credential()?;
        login.save(&target)?;
        if let Ok(mut slot) = ACCESS.lock() {
            keep_access(&mut slot, &target, &tokens);
        }
        Ok(account)
    }

    fn exchange(self, check: Check<'_>) -> Result<(DriveAccount, Login, Tokens)> {
        let deadline = Instant::now() + LOGIN_LIMIT;
        let issuer = (self.service.kind == DriveService::GoogleDrive)
            .then_some("https://accounts.google.com");
        let code = await_code(
            &self.listener,
            &self.host,
            &self.state,
            issuer,
            true,
            deadline,
            check,
        )?;
        let mut form = Form::new(&BTreeMap::new())?;
        for (name, value) in [
            ("grant_type", "authorization_code"),
            ("client_id", self.account.client_id.as_str()),
            ("code", code.as_str()),
            (
                "redirect_uri",
                &format!("http://{}/oauth/callback", self.host),
            ),
            ("code_verifier", self.verifier.as_str()),
        ] {
            form.add(name, value)?;
        }
        if !self.client_secret.is_empty() {
            form.add("client_secret", &self.client_secret)?;
        }
        let body = Http::new()?
            .post(&self.service.token, form, deadline, check, false)
            .with_context(|| {
                format!(
                    "{} did not accept this app. Check its client ID, redirect address and permissions",
                    self.service.kind.label()
                )
            })?;
        let mut tokens = Tokens::decode(&body)?;
        let login = Login {
            version: 1,
            refresh_token: tokens
                .refresh_token
                .take()
                .context("The sign-in returned no lasting login")?,
            client_secret: self.client_secret.to_string(),
        };
        Ok((self.account, login, tokens))
    }
}

/// The access for one upload; asks for a new one only when the last has expired.
fn access(account: &DriveAccount, check: Check<'_>) -> Result<Zeroizing<String>> {
    let target = account.credential()?;
    let mut slot = ACCESS.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(access) = &*slot
        && access.target == target
        && Instant::now() < access.until
    {
        return Ok(access.token.clone());
    }
    let mut login = Login::read(&target)?;
    let tokens = refresh(&account.service.service(), account, &login, check)?;
    if let Some(next) = tokens
        .refresh_token
        .as_ref()
        .filter(|next| **next != login.refresh_token)
    {
        login.refresh_token.zeroize();
        login.refresh_token = next.clone();
        // The one before keeps working for a while, so this upload can go on.
        if let Err(error) = login.save(&target) {
            tracing::warn!(%error, "the renewed login of the cloud drive was not stored");
        }
    }
    keep_access(&mut slot, &target, &tokens);
    Ok(Zeroizing::new(tokens.access_token.clone()))
}

fn refresh(
    service: &Service,
    account: &DriveAccount,
    login: &Login,
    check: Check<'_>,
) -> Result<Tokens> {
    let deadline = Instant::now() + Duration::from_secs(60);
    active(check, deadline)?;
    let mut form = Form::new(&BTreeMap::new())?;
    form.add("grant_type", "refresh_token")?;
    form.add("client_id", &account.client_id)?;
    form.add("refresh_token", &login.refresh_token)?;
    if !login.client_secret.is_empty() {
        form.add("client_secret", &login.client_secret)?;
    }
    let body = Http::new()?
        .post(&service.token, form, deadline, check, false)
        .with_context(|| {
            format!(
                "{} did not renew the login. If this happens again, set up the destination again",
                service.kind.label()
            )
        })?;
    Tokens::decode(&body)
}

fn forget_access() {
    if let Ok(mut slot) = ACCESS.lock() {
        *slot = None;
    }
}

/// Sends one file under a random name and returns its public link. Call on a worker.
pub(crate) fn upload_to_drive(
    account: &DriveAccount,
    file: std::fs::File,
    extension: &str,
    cancel: &crate::UploadCancellation,
    progress: Option<crate::UploadProgressReporter>,
) -> Result<String> {
    account.validate()?;
    let length = file.metadata()?.len();
    let most = match account.service {
        // More would need its upload sessions.
        DriveService::OneDrive => 250 * 1000 * 1000,
        DriveService::GoogleDrive | DriveService::Dropbox => crate::MAX_UPLOAD_BYTES,
    };
    ensure!(
        (1..=most).contains(&length),
        "The file is empty or too large for this cloud drive"
    );
    let token = access(account, &|| cancel.check())?;
    let name = format!("{}.{extension}", crate::cuid2(24));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?;
    let service = account.service.service();
    runtime.block_on(async {
        tokio::select! {
            biased;
            _ = cancel.wait() => anyhow::bail!("Upload canceled. The file may already be in your drive."),
            result = send(&service, &token, file, length, &name, cancel, progress) => result,
        }
    })
}

async fn send(
    service: &Service,
    token: &str,
    file: std::fs::File,
    length: u64,
    name: &str,
    cancel: &crate::UploadCancellation,
    progress: Option<crate::UploadProgressReporter>,
) -> Result<String> {
    let client = crate::network::through_proxy(reqwest::Client::builder())?
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(10))
        .pool_max_idle_per_host(1)
        .build()?;
    let mut login = HeaderValue::from_str(&format!("Bearer {token}"))?;
    login.set_sensitive(true);
    let post = |url: String| client.post(url).header(AUTHORIZATION, login.clone());
    let moved = Arc::new(AtomicU64::new(0));
    let part = |start: u64, part: u64| {
        crate::upload::file_body(&file, start, part, length, &moved, cancel, progress.clone())
    };
    let content = &service.content;
    let kind = crate::storage_target::content_type(name.rsplit('.').next().unwrap_or_default());
    // Of a file that goes in parts, what the last request no longer has to send.
    let mut sent = 0;
    let stored = match service.kind {
        DriveService::GoogleDrive => {
            let url = format!("{content}/files?uploadType=resumable&fields=id,webViewLink");
            let request = post(url)
                .header("x-upload-content-type", kind)
                .header("x-upload-content-length", length)
                .json(&serde_json::json!({ "name": name }));
            let started = while_moving(&moved, checked(request, service.kind)).await?;
            let session = started
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| reqwest::Url::parse(value).ok())
                .context("Google Drive named no address for the file")?;
            ensure!(
                session.origin() == reqwest::Url::parse(content)?.origin(),
                "Google Drive named an address on another server"
            );
            client.put(session).header(CONTENT_TYPE, kind)
        }
        DriveService::OneDrive => client
            .put(format!("{content}/me/drive/root:/Shotlet/{name}:/content"))
            .header(AUTHORIZATION, login.clone())
            .header(CONTENT_TYPE, kind),
        DriveService::Dropbox => {
            let commit = serde_json::json!({
                "path": format!("/Shotlet/{name}"), "mode": "add", "mute": true,
            });
            let call = |path: &str, options: serde_json::Value| {
                post(format!("{content}/files/{path}"))
                    .header("dropbox-api-arg", options.to_string())
                    .header(CONTENT_TYPE, "application/octet-stream")
            };
            if length <= DROPBOX_PART {
                call("upload", commit)
            } else {
                let request = call("upload_session/start", serde_json::json!({}))
                    .header(CONTENT_LENGTH, DROPBOX_PART)
                    .body(part(0, DROPBOX_PART).await?);
                let started = while_moving(&moved, answer(request, service.kind)).await?;
                let session = started["session_id"]
                    .as_str()
                    .context("Dropbox did not start the upload")?;
                sent = DROPBOX_PART;
                while length - sent > DROPBOX_PART {
                    let cursor = serde_json::json!({
                        "cursor": { "session_id": session, "offset": sent },
                    });
                    let request = call("upload_session/append_v2", cursor)
                        .header(CONTENT_LENGTH, DROPBOX_PART)
                        .body(part(sent, DROPBOX_PART).await?);
                    while_moving(&moved, checked(request, service.kind)).await?;
                    sent += DROPBOX_PART;
                }
                let finish = serde_json::json!({
                    "cursor": { "session_id": session, "offset": sent }, "commit": commit,
                });
                call("upload_session/finish", finish)
            }
        }
    }
    .header(CONTENT_LENGTH, length - sent)
    .body(part(sent, length - sent).await?);
    let stored = while_moving(&moved, answer(stored, service.kind)).await?;
    let waiting = AtomicU64::new(0);
    let shared = while_moving(&waiting, share(service, &post, &stored));
    shared.await.with_context(|| {
        format!(
            "The file is in {}, but there is no link to it",
            service.kind.label()
        )
    })
}

/// Makes the stored file readable for everyone who has the link.
async fn share(
    service: &Service,
    post: &impl Fn(String) -> reqwest::RequestBuilder,
    stored: &serde_json::Value,
) -> Result<String> {
    let api = &service.api;
    let id = || {
        stored["id"]
            .as_str()
            .filter(|id| {
                (1..=256).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_-!.".contains(&b))
            })
            .context("The answer does not name the file")
    };
    let link = match service.kind {
        DriveService::GoogleDrive => {
            let request = post(format!("{api}/files/{}/permissions", id()?))
                .json(&serde_json::json!({ "type": "anyone", "role": "reader" }));
            answer(request, service.kind).await?;
            stored["webViewLink"].as_str().map(str::to_owned)
        }
        DriveService::OneDrive => {
            let request = post(format!("{api}/me/drive/items/{}/createLink", id()?))
                .json(&serde_json::json!({ "type": "view", "scope": "anonymous" }));
            let shared = answer(request, service.kind).await?;
            shared["link"]["webUrl"].as_str().map(str::to_owned)
        }
        DriveService::Dropbox => {
            let path = stored["path_lower"]
                .as_str()
                .context("The answer does not name the file")?;
            let request = post(format!("{api}/sharing/create_shared_link_with_settings"))
                .json(&serde_json::json!({ "path": path, "settings": { "audience": "public" } }));
            let shared = answer(request, service.kind).await?;
            shared["url"].as_str().map(str::to_owned)
        }
    };
    link.filter(|link| link.starts_with("https://"))
        .context("The answer contains no link")
}

async fn checked(
    request: reqwest::RequestBuilder,
    service: DriveService,
) -> Result<reqwest::Response> {
    let label = service.label();
    let response = request
        .send()
        .await
        .map_err(|error| error.without_url())
        .with_context(|| format!("{label} did not answer"))?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    if status.as_u16() == 401 {
        forget_access();
        anyhow::bail!(
            "{label} no longer accepts the login. Try again or set up the destination again."
        );
    }
    let bytes = limited(response).await.unwrap_or_default();
    let answer = serde_json::from_slice(&bytes).unwrap_or_default();
    let reason = reason(&answer);
    anyhow::bail!(
        "{label} refused the request (HTTP {}){reason}",
        status.as_u16()
    )
}

/// The short explanation of the service, if it sent one.
fn reason(answer: &serde_json::Value) -> String {
    let text = answer["error"]["message"]
        .as_str()
        .or_else(|| answer["error_summary"].as_str());
    text.map_or_else(String::new, |text| {
        let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
        format!(": {text}")
    })
}

async fn answer(
    request: reqwest::RequestBuilder,
    service: DriveService,
) -> Result<serde_json::Value> {
    let bytes = limited(checked(request, service).await?).await?;
    serde_json::from_slice(&bytes)
        .with_context(|| format!("The answer of {} is not valid", service.label()))
}

async fn limited(mut response: reqwest::Response) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| error.without_url())?
    {
        ensure!(
            bytes.len() + chunk.len() <= MAX_ANSWER_BYTES,
            "The answer is too long"
        );
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    type Requests = std::thread::JoinHandle<Vec<(String, String)>>;

    /// Answers one request per connection; `{base}` in a head becomes the own address.
    fn server(answers: Vec<(&'static str, &'static str)>) -> (String, Requests) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let own = base.clone();
        let thread = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (head, body) in answers {
                let mut stream = BufReader::new(listener.accept().unwrap().0);
                let (mut request, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    stream.read_line(&mut line).unwrap();
                    let line = line.trim_end();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = value.trim().parse().unwrap();
                    }
                    request.push_str(line);
                    request.push('\n');
                }
                let mut sent = vec![0; length];
                stream.read_exact(&mut sent).unwrap();
                let head = head.replace("{base}", &own);
                write!(
                    stream.get_mut(),
                    "HTTP/1.1 {head}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                seen.push((request, String::from_utf8(sent).unwrap()));
            }
            seen
        });
        (base, thread)
    }

    fn local(kind: DriveService, base: &str) -> Service {
        Service {
            kind,
            authorize: format!("{base}/authorize"),
            token: format!("{base}/token"),
            content: format!("{base}/content"),
            api: format!("{base}/api"),
        }
    }

    fn upload(service: &Service) -> Result<String> {
        let path = std::env::temp_dir().join(format!("drive-{}.png", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"synthetic")?;
        let file = std::fs::File::open(&path)?;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let result = runtime.block_on(send(
            service,
            "synthetic-token",
            file,
            9,
            "name.png",
            &crate::UploadCancellation::default(),
            None,
        ));
        std::fs::remove_file(path)?;
        result
    }

    #[test]
    fn every_service_stores_the_file_and_then_shares_it() -> Result<()> {
        let cases = [
            (
                DriveService::GoogleDrive,
                vec![
                    ("200 OK\r\nlocation: {base}/session", ""),
                    (
                        "200 OK",
                        r#"{"id":"f1","webViewLink":"https://drive.example/f1"}"#,
                    ),
                    ("200 OK", "{}"),
                ],
                "https://drive.example/f1",
                vec![
                    "POST /content/files?",
                    "PUT /session ",
                    "POST /api/files/f1/permissions ",
                ],
            ),
            (
                DriveService::OneDrive,
                vec![
                    ("201 Created", r#"{"id":"AB!12"}"#),
                    (
                        "201 Created",
                        r#"{"link":{"webUrl":"https://1drv.example/x"}}"#,
                    ),
                ],
                "https://1drv.example/x",
                vec![
                    "PUT /content/me/drive/root:/Shotlet/name.png:/content ",
                    "POST /api/me/drive/items/AB!12/createLink ",
                ],
            ),
            (
                DriveService::Dropbox,
                vec![
                    ("200 OK", r#"{"path_lower":"/shotlet/name.png"}"#),
                    ("200 OK", r#"{"url":"https://box.example/x?dl=0"}"#),
                ],
                "https://box.example/x?dl=0",
                vec![
                    "POST /content/files/upload ",
                    "POST /api/sharing/create_shared_link_with_settings ",
                ],
            ),
        ];
        for (kind, answers, link, starts) in cases {
            let (base, requests) = server(answers);
            assert_eq!(upload(&local(kind, &base))?, link);
            let requests = requests.join().unwrap();
            for ((head, _), start) in requests.iter().zip(&starts) {
                assert!(head.starts_with(start), "{head}");
                // The address of a Google upload is a secret of its own and gets no login.
                let session = head.starts_with("PUT /session");
                assert_eq!(
                    head.contains("authorization: Bearer synthetic-token"),
                    !session
                );
            }
            assert!(requests.iter().any(|(_, body)| body == "synthetic"));
        }
        Ok(())
    }

    #[test]
    fn a_file_without_a_link_is_reported_as_stored() {
        let (base, requests) = server(vec![
            ("201 Created", r#"{"id":"AB12"}"#),
            ("403 Forbidden", r#"{"error":{"message":"Sharing is off"}}"#),
        ]);
        let error = format!(
            "{:#}",
            upload(&local(DriveService::OneDrive, &base)).unwrap_err()
        );
        assert!(error.contains("The file is in OneDrive") && error.contains("Sharing is off"));
        requests.join().unwrap();
        // An address on another server never gets the file.
        let (base, requests) = server(vec![("200 OK\r\nlocation: http://127.0.0.2/x", "")]);
        assert!(upload(&local(DriveService::GoogleDrive, &base)).is_err());
        requests.join().unwrap();
    }

    #[test]
    fn a_sign_in_uses_the_browser_answer_once_and_keeps_the_secret_out_of_the_profile() {
        let (base, requests) = server(vec![(
            "200 OK",
            r#"{"access_token":"a.b","token_type":"bearer","refresh_token":"r","expires_in":3600}"#,
        )]);
        let service = local(DriveService::GoogleDrive, &base);
        let sign_in = DriveSignIn::start_with(service, " client ", "not-so-secret").unwrap();
        let url = reqwest::Url::parse(sign_in.url()).unwrap();
        let query: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["code_challenge_method"], "S256");
        assert!(!url.as_str().contains("not-so-secret"));
        let host = sign_in.host.clone();
        assert_eq!(
            query["redirect_uri"],
            format!("http://{host}/oauth/callback")
        );
        let state = query["state"].clone();
        let browser = std::thread::spawn(move || {
            for (state, ending) in [("wrong", "400"), (&*state, "200")] {
                let mut stream = std::net::TcpStream::connect(&host).unwrap();
                write!(
                    stream,
                    "GET /oauth/callback?state={state}&code=c&iss=https%3A%2F%2Faccounts.google.com HTTP/1.1\r\nHost: {host}\r\n\r\n"
                )
                .unwrap();
                let mut answer = String::new();
                stream.read_to_string(&mut answer).unwrap();
                assert!(
                    answer.starts_with(&format!("HTTP/1.1 {ending}")),
                    "{answer}"
                );
            }
        });
        let (account, login, tokens) = sign_in.exchange(&|| Ok(())).unwrap();
        browser.join().unwrap();
        assert_eq!(
            (&*login.refresh_token, &*login.client_secret),
            ("r", "not-so-secret")
        );
        assert_eq!(tokens.access_token, "a.b");
        let profile = serde_json::to_string(&account).unwrap();
        assert!(profile.contains("client") && !profile.contains("secret"));
        let sent = &requests.join().unwrap()[0].1;
        assert!(sent.contains("code=c&") && sent.contains("code_verifier="));
        // Canceling ends the wait.
        let service = local(DriveService::OneDrive, "http://127.0.0.1:9");
        let sign_in = DriveSignIn::start_with(service, "client", "").unwrap();
        assert!(sign_in.exchange(&|| anyhow::bail!("canceled")).is_err());
        assert!(DriveSignIn::start(DriveService::OneDrive, "", "").is_err());
    }

    #[test]
    fn a_drive_is_a_destination_that_survives_a_round_trip() -> Result<()> {
        for service in [DriveService::GoogleDrive, DriveService::OneDrive, DriveService::Dropbox] {
            let account = DriveAccount::new(service, "client")?;
            let destination = crate::UploadDestination::drive(account)?;
            assert_eq!(destination.request_method(), service.label());
            let json = serde_json::to_vec(&destination)?;
            assert!(crate::UploadDestination::from_json_snapshot(&json)? == destination);
        }
        Ok(())
    }
}
