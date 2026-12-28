//! Updates from the project's GitHub releases.
//!
//! A release is trusted only through `release.json`, signed with the project's Ed25519 key. GitHub
//! supplies the list of versions and the display-only notes, nothing that decides what runs.
//! On Windows the downloaded program replaces the running one after it has quit; a copy of the
//! previous program does the replacement and puts itself back if the new one fails to start.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    ffi::{OsStr, OsString},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering as Atomic},
    time::{Duration, Instant},
};

const REPOSITORY: &str = "lejylabs/screenshots";
/// Where people report bugs. The form starts with the exact version; nothing is sent by opening it.
pub fn issues_page() -> String {
    format!(
        "https://github.com/{REPOSITORY}/issues/new?body=Version%3A%20{}%20({})%0A%0A",
        crate::version(),
        std::env::consts::OS
    )
}

const PUBLIC_KEY: &str = include_str!("../../../config/update-public-key.txt");
/// The other half is on GitHub, so this key counts for nightly versions and nothing else.
const NIGHTLY_PUBLIC_KEY: &str = include_str!("../../../config/nightly-public-key.txt");
const FINISH: &str = "--finish-update";
const MAX_PROGRAM: u64 = 512 * 1024 * 1024;
const DAY: i64 = 24 * 60 * 60;

/// Which versions are offered. Each channel includes the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UpdateChannel {
    Release,
    Preview,
    Nightly,
}

/// `1.2.3`, or a preview such as `1.2.3-alpha.4`. Previews come before their release.
/// A nightly names what it was built on top of and follows it: `1.2.3-alpha.4.nightly.<date>.<run>`
/// comes before `1.2.3-alpha.5`. After the release `1.2.3` it is `1.2.4-nightly.<date>.<run>`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Version {
    numbers: [u32; 3],
    preview: Option<(u8, u32)>,
    nightly: Option<(u32, u32)>,
}

impl Version {
    fn parse(value: &str) -> Option<Self> {
        let number = |text: &str| {
            (text == "0" || !text.starts_with('0') && text.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| text.parse().ok())
                .flatten()
        };
        let (base, preview) = match value.split_once('-') {
            Some((base, preview)) => (base, Some(preview)),
            None => (value, None),
        };
        let mut parts = base.split('.').map(number);
        let numbers = [parts.next()??, parts.next()??, parts.next()??];
        if parts.next().is_some() {
            return None;
        }
        let Some(preview) = preview else {
            return Some(Self { numbers, preview: None, nightly: None });
        };
        let mut parts = preview.split('.').peekable();
        // Without a stage of its own, a nightly comes before the first alpha.
        let stage = if parts.peek() == Some(&"nightly") {
            (0, 0)
        } else {
            let name = parts.next()?;
            let stage = ["alpha", "beta", "rc"].iter().position(|stage| *stage == name)?;
            (stage as u8 + 1, number(parts.next()?)?)
        };
        let nightly = match parts.next() {
            None => None,
            Some("nightly") => Some((number(parts.next()?)?, number(parts.next()?)?)),
            Some(_) => return None,
        };
        parts.next().is_none().then_some(Self { numbers, preview: Some(stage), nightly })
    }

    fn channel(&self) -> UpdateChannel {
        match (self.nightly, self.preview) {
            (Some(_), _) => UpdateChannel::Nightly,
            (None, Some(_)) => UpdateChannel::Preview,
            (None, None) => UpdateChannel::Release,
        }
    }

    /// The only key that may sign this version.
    fn key(&self) -> &'static str {
        match self.channel() {
            UpdateChannel::Nightly => NIGHTLY_PUBLIC_KEY,
            _ => PUBLIC_KEY,
        }
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        // A release has no preview part and follows all of them.
        let stage = |version: &Self| version.preview.unwrap_or((u8::MAX, 0));
        (self.numbers, stage(self), self.nightly).cmp(&(other.numbers, stage(other), other.nightly))
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseArtifact {
    pub target: String,
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseManifest {
    pub format: u32,
    pub version: String,
    pub artifacts: Vec<ReleaseArtifact>,
}

impl ReleaseManifest {
    /// Checks the signature before reading a single field.
    pub fn verified(manifest: &[u8], signature: &[u8], public_key_hex: &str) -> Result<Self> {
        let key = decode_hex(public_key_hex.trim()).context("Invalid update key")?;
        aws_lc_rs::signature::UnparsedPublicKey::new(&aws_lc_rs::signature::ED25519, key)
            .verify(manifest, signature)
            .map_err(|_| anyhow::anyhow!("The update is not signed by this project"))?;
        let manifest: Self = serde_json::from_slice(manifest).context("Unreadable update description")?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(self.format == 1, "This update needs a newer version of the app");
        ensure!(Version::parse(&self.version).is_some(), "Invalid update version");
        for artifact in &self.artifacts {
            ensure!(
                !artifact.file.is_empty()
                    && artifact.file.len() <= 100
                    && !artifact.file.starts_with('.')
                    && artifact
                        .file
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)),
                "Invalid update file name"
            );
            ensure!(
                (1..=MAX_PROGRAM).contains(&artifact.size)
                    && decode_hex(&artifact.sha256).is_some_and(|digest| digest.len() == 32),
                "Invalid update file description"
            );
        }
        Ok(())
    }
}

fn decode_hex(value: &str) -> Option<Vec<u8>> {
    (value.len().is_multiple_of(2) && value.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| {
        (0..value.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&value[at..at + 2], 16).unwrap())
            .collect()
    })
}

#[derive(Clone, Debug)]
pub struct AvailableUpdate {
    pub version: String,
    /// Plain text from the release page; not covered by the signature.
    pub notes: String,
    program: Option<ReleaseArtifact>,
}

impl AvailableUpdate {
    pub fn page(&self) -> String {
        format!("https://github.com/{REPOSITORY}/releases/tag/v{}", self.version)
    }

    /// Whether this program can replace itself, or why the user has to download it.
    pub fn can_install(&self) -> Result<()> {
        ensure!(self.program.is_some(), "This release has no download for your system");
        replaceable(&std::env::current_exe()?)
    }

    #[doc(hidden)]
    pub fn synthetic(version: &str, notes: &str) -> Self {
        Self { version: version.into(), notes: notes.into(), program: None }
    }
}

fn replaceable(program: &Path) -> Result<()> {
    ensure!(cfg!(target_os = "windows"), "Please download the new version from the release page");
    ensure!(
        !program.components().any(|part| part.as_os_str().eq_ignore_ascii_case("WindowsApps"))
            && !program.ancestors().skip(1).take(3).any(|folder| {
                folder.join(".screenshots-version.json").exists()
                    || folder.join(".screenshots-install.json").exists()
            }),
        "This copy was installed as a package and is updated there"
    );
    Ok(())
}

#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<ListedAsset>,
}
#[derive(Deserialize)]
struct ListedAsset {
    name: String,
}

/// Newest complete release above `current`, with its notes.
fn newest(listed: Vec<Listed>, current: &Version, channel: UpdateChannel) -> Option<(Version, String, String)> {
    listed
        .into_iter()
        .filter(|release| {
            !release.draft
                && ["release.json", "release.json.sig"]
                    .iter()
                    .all(|name| release.assets.iter().any(|asset| asset.name == *name))
        })
        .filter_map(|release| {
            let name = release.tag_name.strip_prefix('v')?.to_owned();
            Some((Version::parse(&name)?, name, release.body.unwrap_or_default()))
        })
        .filter(|(version, ..)| version > current && version.channel() <= channel)
        .max_by(|left, right| left.0.cmp(&right.0))
        .map(|(version, name, notes)| {
            let notes = notes
                .replace('\r', "")
                .chars()
                .filter(|letter| *letter == '\n' || !letter.is_control())
                .take(6000)
                .collect();
            (version, name, notes)
        })
}

fn client() -> Result<reqwest::Client> {
    // Release files are served from GitHub's storage hosts after a redirect.
    let redirects = reqwest::redirect::Policy::custom(|attempt| {
        let known = attempt.url().scheme() == "https"
            && attempt
                .url()
                .host_str()
                .is_some_and(|host| host == "github.com" || host.ends_with(".githubusercontent.com"));
        if known && attempt.previous().len() <= 4 {
            attempt.follow()
        } else {
            attempt.stop()
        }
    });
    Ok(crate::network::through_proxy_or_system(reqwest::Client::builder())?
        .redirect(redirects)
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .user_agent("screenshots-app")
        .build()?)
}

fn run<T>(work: impl Future<Output = Result<T>>) -> Result<T> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .max_blocking_threads(1)
        .build()?
        .block_on(work)
}

async fn open(client: &reqwest::Client, url: &str) -> Result<reqwest::Response> {
    let response = client.get(url).send().await.map_err(|error| {
        anyhow::anyhow!(if error.is_timeout() {
            "GitHub did not answer in time"
        } else {
            "GitHub could not be reached"
        })
    })?;
    match response.status().as_u16() {
        200 => Ok(response),
        403 | 429 => bail!("GitHub is limiting requests, please try again later"),
        status => bail!("GitHub answered with status {status}"),
    }
}

async fn fetch(client: &reqwest::Client, url: &str, limit: usize) -> Result<Vec<u8>> {
    let mut response = open(client, url).await?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.context("The connection was interrupted")? {
        ensure!(bytes.len() + chunk.len() <= limit, "GitHub sent an unexpected answer");
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn file_url(version: &str, file: &str) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/v{version}/{file}")
}

/// Blocking. None means this version is the newest one.
pub fn check_for_update(channel: UpdateChannel) -> Result<Option<AvailableUpdate>> {
    let current = Version::parse(crate::version()).context("This build has no release version")?;
    run(async move {
        let client = client()?;
        let list = format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=20");
        let listed = serde_json::from_slice(&fetch(&client, &list, 4 * 1024 * 1024).await?)
            .context("GitHub sent an unexpected answer")?;
        let Some((found, version, notes)) = newest(listed, &current, channel) else {
            return Ok(None);
        };
        let manifest = fetch(&client, &file_url(&version, "release.json"), 64 * 1024).await?;
        let signature = fetch(&client, &file_url(&version, "release.json.sig"), 64).await?;
        let manifest = ReleaseManifest::verified(&manifest, &signature, found.key())?;
        // Otherwise an old signed release could be offered under a new name.
        ensure!(manifest.version == version, "The update does not match its release");
        let program = manifest
            .artifacts
            .into_iter()
            .find(|artifact| artifact.target == TARGET);
        Ok(Some(AvailableUpdate { version, notes, program }))
    })
}

const TARGET: &str = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
    "x86_64-pc-windows-msvc"
} else {
    ""
};

/// Files beside the program: the download, and the previous program that performs the replacement.
struct Files {
    program: PathBuf,
    download: PathBuf,
    previous: PathBuf,
}

impl Files {
    fn beside(program: &Path) -> Result<Self> {
        let stem = program
            .file_stem()
            .and_then(OsStr::to_str)
            .context("Unsupported program name")?;
        Ok(Self {
            download: program.with_file_name(format!("{stem}.update.exe")),
            previous: program.with_file_name(format!("{stem}.previous.exe")),
            program: program.to_owned(),
        })
    }
}

/// Downloaded and checked, waiting for a restart.
#[derive(Clone, Debug)]
pub struct ReadyUpdate {
    version: String,
    size: u64,
    sha256: String,
}

fn matches(file: &Path, size: u64, sha256: &str) -> Result<bool> {
    use sha2::Digest;
    use std::io::Read;
    let mut source = fs::File::open(file)?;
    if source.metadata()?.len() != size {
        return Ok(false);
    }
    let mut digest = sha2::Sha256::new();
    let mut part = vec![0; 64 * 1024];
    loop {
        match source.read(&mut part)? {
            0 => break,
            count => digest.update(&part[..count]),
        }
    }
    Ok(decode_hex(sha256).is_some_and(|expected| digest.finalize()[..] == expected[..]))
}

/// Blocking. Leaves nothing behind when it fails or is canceled.
pub fn download_update(
    update: &AvailableUpdate,
    canceled: &AtomicBool,
    progress: &crate::UploadProgressReporter,
) -> Result<ReadyUpdate> {
    update.can_install()?;
    let artifact = update.program.clone().context("No download for this system")?;
    let files = Files::beside(&std::env::current_exe()?)?;
    let result = run(async {
        let mut file = fs::File::create(&files.download)
            .context("The program folder is not writable; please download the new version yourself")?;
        let mut response = open(&client()?, &file_url(&update.version, &artifact.file)).await?;
        let mut done = 0;
        while let Some(chunk) = response.chunk().await.context("The connection was interrupted")? {
            ensure!(!canceled.load(Atomic::Relaxed), "Download canceled");
            done += chunk.len() as u64;
            ensure!(done <= artifact.size, "The download is larger than announced");
            file.write_all(&chunk).context("Could not save the download")?;
            progress.report(done, artifact.size);
        }
        file.sync_all()?;
        Ok(())
    })
    .and_then(|()| {
        ensure!(
            matches(&files.download, artifact.size, &artifact.sha256)?,
            "The download is damaged; please try again"
        );
        Ok(ReadyUpdate {
            version: update.version.clone(),
            size: artifact.size,
            sha256: artifact.sha256,
        })
    });
    if result.is_err() {
        let _ = fs::remove_file(&files.download);
    }
    result
}

/// Starts the helper; the caller must quit right after. Nothing is replaced before that.
pub fn install_update(ready: &ReadyUpdate) -> Result<()> {
    let files = Files::beside(&std::env::current_exe()?)?;
    ensure!(
        matches(&files.download, ready.size, &ready.sha256)?,
        "The download changed; please download it again"
    );
    fs::copy(&files.program, &files.previous).context("Could not back up the current version")?;
    UpdateState::change(|state| {
        state.pending = Some(ready.version.clone());
        state.failed = None;
    })?;
    let started = detached(&files.previous)
        .arg(FINISH)
        .arg(std::process::id().to_string())
        .arg(files.program.file_name().context("Unsupported program name")?)
        .args([ready.size.to_string(), ready.sha256.clone()])
        .spawn()
        .context("Could not start the update");
    if started.is_err() {
        let _ = UpdateState::change(|state| state.pending = None);
    }
    started.map(drop)
}

fn detached(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(folder) = program.parent() {
        command.current_dir(folder);
    }
    command
}

/// Helper mode of the program, selected by its first argument. Returns whether it ran.
pub fn try_finish_update(arguments: &[OsString]) -> Result<bool> {
    if arguments.first().is_none_or(|first| first != FINISH) {
        return Ok(false);
    }
    let text = |at: usize| arguments.get(at).and_then(|value| value.to_str()).context("Invalid update request");
    ensure!(arguments.len() == 5, "Invalid update request");
    let (process, name) = (text(1)?.parse()?, text(2)?);
    let (size, sha256) = (text(3)?.parse()?, text(4)?);
    ensure!(
        Path::new(name).file_name() == Some(OsStr::new(name)),
        "Invalid update request"
    );
    let files = Files::beside(&std::env::current_exe()?.with_file_name(name))?;
    ensure!(files.previous == std::env::current_exe()?, "Invalid update request");
    let state = UpdateState::path()?;
    if !wait_for_exit(process, Duration::from_secs(300)) {
        // The app is still busy; keep it as it is.
        let _ = fs::remove_file(&files.download);
        UpdateState::change_at(&state, |state| state.pending = None)?;
        return Ok(true);
    }
    replace(&files, size, sha256, &state, Duration::from_secs(20), Duration::from_secs(30), |program| {
        Ok(detached(program).arg("--show").spawn()?)
    })?;
    Ok(true)
}

trait Running {
    /// None while running, then whether it ended normally.
    fn ended(&mut self) -> Option<bool>;
}
impl Running for Child {
    fn ended(&mut self) -> Option<bool> {
        self.try_wait().ok().flatten().map(|status| status.success())
    }
}

/// Swaps the program and starts it. Anything short of a working new version ends with the old one.
fn replace<R: Running>(
    files: &Files,
    size: u64,
    sha256: &str,
    state: &Path,
    replace_limit: Duration,
    start_limit: Duration,
    start: impl Fn(&Path) -> Result<R>,
) -> Result<()> {
    let give_up = |restore: bool| -> Result<()> {
        if restore {
            fs::copy(&files.previous, &files.download)?;
            persistently(replace_limit, || fs::rename(&files.download, &files.program))?;
        }
        let _ = fs::remove_file(&files.download);
        UpdateState::change_at(state, |state| {
            state.failed = state.pending.take();
            // Automatic checks stay quiet about a version that does not run here.
            state.skipped = state.failed.clone();
        })?;
        start(&files.program).map(drop)
    };
    // A capture helper of the app may hold the file for a moment longer.
    if !matches(&files.download, size, sha256).unwrap_or(false)
        || persistently(replace_limit, || fs::rename(&files.download, &files.program)).is_err()
    {
        return give_up(false);
    }
    let Ok(mut program) = start(&files.program) else {
        return give_up(true);
    };
    let started = Instant::now();
    while started.elapsed() < start_limit {
        // The new version clears this once its window has appeared.
        if UpdateState::load_at(state).pending.is_none() {
            return Ok(());
        }
        match program.ended() {
            Some(true) => return Ok(()),
            Some(false) => return give_up(true),
            None => std::thread::sleep(Duration::from_millis(200)),
        }
    }
    Ok(())
}

fn persistently(limit: Duration, mut action: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    let started = Instant::now();
    loop {
        match action() {
            Err(_) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(200)),
            result => return result,
        }
    }
}

/// Written by packaging/windows/setup.iss.
#[cfg(target_os = "windows")]
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\lejylabs.screenshots_is1";

/// Windows lists the version that setup installed; an update replaces only the program.
/// Changes nothing unless `program` is the installed copy.
#[cfg(target_os = "windows")]
fn show_installed_version(key: &str, program: &Path, version: &str) {
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
    };
    let wide = |value: &str| value.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let key = wide(key);
    let mut folder = [0u16; 1024];
    let mut bytes = size_of_val(&folder) as u32;
    // SAFETY: names are NUL-terminated and `bytes` is the size of `folder`.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide("InstallLocation").as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            folder.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let length = (bytes as usize / 2).saturating_sub(1);
    let same = || {
        let installed = fs::canonicalize(String::from_utf16_lossy(&folder[..length])).ok()?;
        Some(installed == fs::canonicalize(program.parent()?).ok()?)
    };
    if status != 0 || length == 0 || same() != Some(true) {
        return;
    }
    let version = wide(version);
    // SAFETY: the value is NUL-terminated and its size is passed in bytes.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            wide("DisplayVersion").as_ptr(),
            REG_SZ,
            version.as_ptr().cast(),
            size_of_val(&version[..]) as u32,
        )
    };
    if status != 0 {
        tracing::warn!(status, "installed version could not be updated");
    }
}

#[cfg(target_os = "windows")]
fn wait_for_exit(process: u32, limit: Duration) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    // SAFETY: the handle is checked, used and closed only here.
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, process);
        if handle.is_null() {
            return true;
        }
        let result = WaitForSingleObject(handle, limit.as_millis() as u32);
        CloseHandle(handle);
        result == WAIT_OBJECT_0
    }
}
#[cfg(not(target_os = "windows"))]
fn wait_for_exit(_: u32, _: Duration) -> bool {
    false
}

/// Preferences and progress of updates, kept apart from the capture settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateState {
    pub automatic: bool,
    /// None follows the installed version: previews stay on previews.
    previews: Option<bool>,
    /// None follows the installed version too.
    nightlies: Option<bool>,
    last_check: i64,
    /// Declined in the app; an automatic check stays quiet about it.
    pub skipped: Option<String>,
    pending: Option<String>,
    failed: Option<String>,
}

impl Default for UpdateState {
    fn default() -> Self {
        Self {
            automatic: true,
            previews: None,
            nightlies: None,
            last_check: 0,
            skipped: None,
            pending: None,
            failed: None,
        }
    }
}

/// What became of the last update, reported once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateOutcome {
    Installed(String),
    RolledBack(String),
}

impl UpdateState {
    pub fn channel(&self) -> UpdateChannel {
        self.channel_for(crate::version())
    }
    fn channel_for(&self, installed: &str) -> UpdateChannel {
        let installed = Version::parse(installed).map_or(UpdateChannel::Release, |version| version.channel());
        if self.nightlies.unwrap_or(installed == UpdateChannel::Nightly) {
            UpdateChannel::Nightly
        } else if self.previews.unwrap_or(installed >= UpdateChannel::Preview) {
            UpdateChannel::Preview
        } else {
            UpdateChannel::Release
        }
    }
    pub fn set_previews(&mut self, previews: bool) {
        self.previews = Some(previews);
    }
    pub fn set_nightlies(&mut self, nightlies: bool) {
        self.nightlies = Some(nightlies);
    }

    /// An automatic check after every program start, otherwise at most one a day.
    pub fn is_due(&self, just_started: bool) -> bool {
        let now = jiff::Timestamp::now().as_second();
        self.automatic && (just_started || !(self.last_check..self.last_check + DAY).contains(&now))
    }
    pub fn checked(&mut self) {
        self.last_check = jiff::Timestamp::now().as_second();
    }

    fn path() -> Result<PathBuf> {
        Ok(crate::CaptureSettings::config_path()?.with_file_name("updates.json"))
    }

    /// Unreadable state only costs an extra check, so it never blocks the app.
    pub fn load() -> Self {
        Self::path().map(|path| Self::load_at(&path)).unwrap_or_default()
    }
    fn load_at(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .filter(|bytes| bytes.len() <= 16384)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn change(change: impl FnOnce(&mut Self)) -> Result<Self> {
        Self::change_at(&Self::path()?, change)
    }
    fn change_at(path: &Path, change: impl FnOnce(&mut Self)) -> Result<Self> {
        let mut state = Self::load_at(path);
        change(&mut state);
        fs::create_dir_all(path.parent().context("Settings folder is unavailable")?)?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temporary, serde_json::to_vec_pretty(&state)?)?;
        fs::rename(&temporary, path)
            .inspect_err(|_| {
                let _ = fs::remove_file(&temporary);
            })
            .context("Could not save the update settings")?;
        Ok(state)
    }

    /// Call once the window works: this is what tells the helper to keep the new version.
    pub fn started() -> Result<Option<UpdateOutcome>> {
        let outcome = Self::started_at(&Self::path()?, crate::version())?;
        #[cfg(target_os = "windows")]
        if outcome.is_some()
            && let Ok(program) = std::env::current_exe()
        {
            show_installed_version(UNINSTALL, &program, crate::version());
        }
        if outcome.is_none()
            && cfg!(target_os = "windows")
            && let Ok(files) = std::env::current_exe().map_err(Into::into).and_then(|path| Files::beside(&path))
        {
            // Kept until the start after a successful update.
            let _ = fs::remove_file(files.previous);
            let _ = fs::remove_file(files.download);
        }
        Ok(outcome)
    }
    fn started_at(path: &Path, current: &str) -> Result<Option<UpdateOutcome>> {
        let state = Self::load_at(path);
        if state.pending.is_none() && state.failed.is_none() {
            return Ok(None);
        }
        Self::change_at(path, |state| {
            state.pending = None;
            state.failed = None;
        })?;
        Ok(match (state.pending, state.failed) {
            (Some(version), _) if version == current => Some(UpdateOutcome::Installed(version)),
            (_, Some(version)) => Some(UpdateOutcome::RolledBack(version)),
            _ => None,
        })
    }
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
