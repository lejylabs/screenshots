//! Synthetic files, keys and processes; no network, no real program is replaced.
use super::*;
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use std::cell::RefCell;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn sha(bytes: &[u8]) -> String {
    use sha2::Digest;
    hex(&sha2::Sha256::digest(bytes))
}
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("shotlet-update-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

#[test]
fn versions_order_previews_before_their_release() {
    let ordered = ["0.1.0-alpha.1", "0.1.0-alpha.2", "0.1.0-alpha.10", "0.1.0-alpha.10.nightly.20261228.9", "0.1.0-alpha.10.nightly.20261228.10", "0.1.0-alpha.10.nightly.20261229.11", "0.1.0-alpha.11", "0.1.0-beta.1", "0.1.0-rc.1", "0.1.0", "0.1.1-nightly.20270101.12", "0.1.1-alpha.1", "0.2.0", "1.0.0"];
    for pair in ordered.windows(2) {
        assert!(Version::parse(pair[0]).unwrap() < Version::parse(pair[1]).unwrap(), "{pair:?}");
    }
    for invalid in ["", "1", "1.2", "1.2.3.4", "01.2.3", "1.2.x", "1.2.3-", "1.2.3-alpha", "1.2.3-alpha.01", "1.2.3-nightly.1", "1.2.3-nightly.1.2.3", "1.2.3-alpha.nightly.1.2", "1.2.3-alpha.1.2", "1.2.3-alpha.1.nightly.01.2", "1.2.3-nightly.1.2.nightly.1.2", "+1.2.3", "1.2.3/../x"] {
        assert!(Version::parse(invalid).is_none(), "{invalid}");
    }
    assert!(Version::parse(crate::version()).is_some());
}

#[test]
fn only_complete_newer_releases_of_the_channel_are_offered() {
    let release = |tag: &str, draft: bool, files: &[&str]| Listed {
        tag_name: tag.into(),
        draft,
        body: Some("Line\r\n\u{1b}[31mnext".into()),
        assets: files.iter().map(|name| ListedAsset { name: (*name).into() }).collect(),
    };
    const ALL: &[&str] = &["release.json", "release.json.sig"];
    let list = || {
        vec![
            release("v0.3.0", true, ALL),
            release("v0.2.5", false, &["release.json"]),
            release("v0.2.0-alpha.2", false, ALL),
            release("v0.1.1", false, ALL),
            release("v0.2.0-alpha.2.nightly.20261228.42", false, ALL),
            release("nonsense", false, ALL),
        ]
    };
    let current = Version::parse("0.1.0").unwrap();
    let (_, name, notes) = newest(list(), &current, UpdateChannel::Preview).unwrap();
    assert_eq!((name.as_str(), notes.as_str()), ("0.2.0-alpha.2", "Line\n[31mnext"));
    assert_eq!(newest(list(), &current, UpdateChannel::Release).unwrap().1, "0.1.1");
    let (nightly, name, _) = newest(list(), &current, UpdateChannel::Nightly).unwrap();
    assert_eq!(name, "0.2.0-alpha.2.nightly.20261228.42");
    // After switching nightlies off, the next preview is an update, the one before it is not.
    assert!(newest(list(), &nightly, UpdateChannel::Preview).is_none());
    let next = newest(vec![release("v0.2.0-alpha.3", false, ALL)], &nightly, UpdateChannel::Preview);
    assert_eq!(next.unwrap().1, "0.2.0-alpha.3");
    assert!(newest(list(), &Version::parse("0.2.0").unwrap(), UpdateChannel::Nightly).is_none());
}

#[test]
fn manifests_need_the_project_signature_and_safe_names() {
    let key = Ed25519KeyPair::generate().unwrap();
    let public = hex(key.public_key().as_ref());
    let manifest = |file: &str| {
        serde_json::to_vec(&ReleaseManifest {
            format: 1,
            version: "0.2.0".into(),
            artifacts: vec![ReleaseArtifact { target: "t".into(), file: file.into(), size: 3, sha256: sha(b"new") }],
        })
        .unwrap()
    };
    let good = manifest("shotlet.exe");
    let signature = key.sign(&good);
    assert!(ReleaseManifest::verified(&good, signature.as_ref(), &public).is_ok());
    let mut changed = good.clone();
    *changed.last_mut().unwrap() = b' ';
    assert!(ReleaseManifest::verified(&changed, signature.as_ref(), &public).is_err());
    let other = hex(Ed25519KeyPair::generate().unwrap().public_key().as_ref());
    assert!(ReleaseManifest::verified(&good, signature.as_ref(), &other).is_err());
    assert!(ReleaseManifest::verified(&good, signature.as_ref(), PUBLIC_KEY).is_err());
    for file in ["../a.exe", "a/b", "", ".hidden", "a b", "a?x"] {
        let bad = manifest(file);
        assert!(ReleaseManifest::verified(&bad, key.sign(&bad).as_ref(), &public).is_err(), "{file}");
    }
    for key in [PUBLIC_KEY, NIGHTLY_PUBLIC_KEY] {
        assert_eq!(decode_hex(key.trim()).unwrap().len(), 32);
    }
    // The nightly key on GitHub must not be able to sign anything else.
    assert_ne!(PUBLIC_KEY.trim(), NIGHTLY_PUBLIC_KEY.trim());
    for (version, key) in [
        ("0.1.0", PUBLIC_KEY),
        ("0.1.0-alpha.5", PUBLIC_KEY),
        ("0.1.0-alpha.5.nightly.20261228.42", NIGHTLY_PUBLIC_KEY),
        ("0.1.1-nightly.20261228.42", NIGHTLY_PUBLIC_KEY),
    ] {
        assert_eq!(Version::parse(version).unwrap().key(), key, "{version}");
    }
}

#[test]
fn the_channel_follows_the_installed_version_until_it_is_chosen() {
    let mut state = UpdateState::default();
    let nightly = "0.1.0-alpha.5.nightly.20261228.42";
    assert_eq!(state.channel_for("0.1.0"), UpdateChannel::Release);
    assert_eq!(state.channel_for("0.1.0-alpha.5"), UpdateChannel::Preview);
    assert_eq!(state.channel_for(nightly), UpdateChannel::Nightly);
    state.set_nightlies(false);
    assert_eq!(state.channel_for(nightly), UpdateChannel::Preview);
    assert_eq!(state.channel_for("0.1.0"), UpdateChannel::Release);
    state.set_nightlies(true);
    assert_eq!(state.channel_for("0.1.0"), UpdateChannel::Nightly);
}

/// How the fake program behaves after it was started.
struct Fake(Option<bool>);
impl Running for Fake {
    fn ended(&mut self) -> Option<bool> {
        self.0
    }
}

/// Returns the program's content afterwards, what was started, and what the next start reports.
fn exchange(name: &str, download: &[u8], ended: Option<bool>, confirms: bool) -> (String, Vec<String>, Option<UpdateOutcome>) {
    let folder = folder(name);
    let files = Files::beside(&folder.join("shotlet.exe")).unwrap();
    fs::write(&files.program, "old").unwrap();
    fs::write(&files.previous, "old").unwrap();
    fs::write(&files.download, download).unwrap();
    let state = folder.join("updates.json");
    UpdateState::change_at(&state, |state| state.pending = Some("0.2.0".into())).unwrap();
    let started = RefCell::new(Vec::new());
    let reported = RefCell::new(None);
    let moment = Duration::from_millis(300);
    replace(&files, 3, &sha(b"new"), &state, moment, moment, |program| {
        let content = fs::read_to_string(program)?;
        if content == "new" && confirms {
            *reported.borrow_mut() = UpdateState::started_at(&state, "0.2.0")?;
        }
        started.borrow_mut().push(content);
        Ok(Fake(ended))
    })
    .unwrap();
    assert!(!files.download.exists());
    let reported = reported.into_inner().or_else(|| UpdateState::started_at(&state, "0.1.0").unwrap());
    let program = fs::read_to_string(&files.program).unwrap();
    fs::remove_dir_all(folder).unwrap();
    (program, started.into_inner(), reported)
}

#[test]
fn a_working_update_stays_and_a_broken_one_is_undone() {
    let installed = Some(UpdateOutcome::Installed("0.2.0".into()));
    let undone = Some(UpdateOutcome::RolledBack("0.2.0".into()));
    let blocked = Some(UpdateOutcome::Blocked("0.2.0".into()));
    let run = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    assert_eq!(exchange("works", b"new", None, true), ("new".into(), run(&["new"]), installed));
    // Crashes before its window appears.
    assert_eq!(exchange("crash", b"new", Some(false), false), ("old".into(), run(&["new", "old"]), undone));
    // Changed on disk after the download was checked: never started.
    assert_eq!(exchange("changed", b"bad", None, false), ("old".into(), run(&["old"]), blocked));
}

#[cfg(target_os = "windows")]
#[test]
fn a_locked_program_keeps_the_download_and_blames_no_version() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let folder = folder("locked");
    let files = Files::beside(&folder.join("shotlet.exe")).unwrap();
    fs::write(&files.program, "old").unwrap();
    fs::write(&files.download, "new").unwrap();
    let state = folder.join("updates.json");
    UpdateState::change_at(&state, |state| state.pending = Some("0.2.0".into())).unwrap();
    // Readable for others, but neither replaced nor deleted: like a virus scanner.
    let lock = fs::OpenOptions::new().read(true).share_mode(1).open(&files.program).unwrap();
    let moment = Duration::from_millis(300);
    let started = RefCell::new(0);
    replace(&files, 3, &sha(b"new"), &state, moment, moment, |_| {
        *started.borrow_mut() += 1;
        Ok(Fake(None))
    })
    .unwrap();
    drop(lock);
    assert_eq!((*started.borrow(), fs::read(&files.program).unwrap()), (1, b"old".to_vec()));
    assert_eq!(fs::read(&files.download).unwrap(), b"new");
    assert_eq!(UpdateState::load_at(&state).skipped, None);
    assert_eq!(UpdateState::started_at(&state, "0.1.0").unwrap(), Some(UpdateOutcome::Blocked("0.2.0".into())));
    assert_eq!(UpdateState::started_at(&state, "0.1.0").unwrap(), None);
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_finished_download_is_found_again_and_any_other_removed() {
    let folder = folder("found");
    let files = Files::beside(&folder.join("shotlet.exe")).unwrap();
    let offer = || {
        let program = ReleaseArtifact { target: "t".into(), file: "a.exe".into(), size: 3, sha256: sha(b"new") };
        Some(AvailableUpdate { program: Some(program), ..AvailableUpdate::synthetic("0.2.0", "") })
    };
    assert!(with_download(offer(), &files).unwrap().ready().is_none());
    fs::write(&files.download, "new").unwrap();
    let found = with_download(offer(), &files).unwrap();
    assert_eq!(found.ready().unwrap().version, "0.2.0");
    assert!(files.download.exists());
    // Interrupted, or of a version that has been replaced since.
    fs::write(&files.download, "ne").unwrap();
    assert!(with_download(offer(), &files).unwrap().ready().is_none());
    assert!(!files.download.exists());
    fs::write(&files.download, "new").unwrap();
    assert!(with_download(None, &files).is_none() && !files.download.exists());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_compressed_program_is_unpacked_within_its_announced_size() {
    let folder = folder("packed");
    let path = folder.join("program");
    let program: Vec<u8> = (0..200_000u32).flat_map(|number| (number / 7).to_le_bytes()).collect();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&program).unwrap();
    let packed = encoder.finish().unwrap();
    assert!(packed.len() < program.len());
    let receive = |bytes: &[u8], size: usize, packed: bool| -> Result<()> {
        let mut file = Receiver::new(fs::File::create(&path)?, size as u64, packed);
        for part in bytes.chunks(777) {
            file.write(part)?;
        }
        file.finish()
    };
    receive(&packed, program.len(), true).unwrap();
    assert!(matches(&path, program.len() as u64, &sha(&program)).unwrap());
    receive(&program, program.len(), false).unwrap();
    assert!(matches(&path, program.len() as u64, &sha(&program)).unwrap());
    let mut changed = packed.clone();
    let middle = changed.len() / 2;
    changed[middle] ^= 0xff;
    let too_long = [&packed[..], b"more"].concat();
    for (bytes, size) in [
        (&packed[..], program.len() - 1),
        (&packed[..packed.len() - 9], program.len()),
        (&changed, program.len()),
        (&too_long, program.len()),
        (b"no gzip", program.len()),
    ] {
        assert_eq!(receive(bytes, size, true).unwrap_err().to_string(), DAMAGED);
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_broken_version_is_not_offered_again_and_state_survives_damage() {
    let folder = folder("state");
    let state = folder.join("updates.json");
    assert_eq!(UpdateState::load_at(&state), UpdateState::default());
    assert!(UpdateState::load_at(&state).is_due(false));
    let saved = UpdateState::change_at(&state, |state| {
        state.checked();
        state.set_nightlies(true);
    })
    .unwrap();
    // Until tomorrow only a new program start asks again.
    assert!(!saved.is_due(false) && saved.is_due(true) && saved.channel() == UpdateChannel::Nightly);
    assert_eq!(UpdateState::load_at(&state), saved);
    // A clock set back must not silence checks for long.
    UpdateState::change_at(&state, |state| state.last_check += 10 * DAY).unwrap();
    assert!(UpdateState::load_at(&state).is_due(false));
    UpdateState::change_at(&state, |state| state.automatic = false).unwrap();
    assert!(!UpdateState::load_at(&state).is_due(true));
    fs::write(&state, "{broken").unwrap();
    assert_eq!(UpdateState::load_at(&state), UpdateState::default());
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn requests_and_packaged_copies_are_refused() {
    let words = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
    assert!(!try_finish_update(&words(&["--show"])).unwrap());
    assert!(try_finish_update(&words(&[FINISH])).is_err());
    assert!(try_finish_update(&words(&[FINISH, "1", "../x.exe", "3", "00"])).is_err());
    let folder = folder("packaged");
    let program = folder.join("versions").join("1").join("shotlet.exe");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    assert_eq!(replaceable(&program).is_ok(), cfg!(target_os = "windows"));
    fs::write(folder.join(".screenshots-install.json"), "{}").unwrap();
    assert!(replaceable(&program).is_err());
    fs::remove_dir_all(folder).unwrap();
}

#[cfg(target_os = "windows")]
#[test]
fn only_the_installed_copy_changes_the_version_windows_shows() {
    use windows_sys::Win32::System::Registry::*;
    let wide = |value: &str| value.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let key = format!(r"Software\lejylabs-shotlet-test-{}", uuid::Uuid::new_v4());
    let set = |name: &str, value: &str| {
        let value = wide(value);
        let bytes = size_of_val(&value[..]) as u32;
        assert_eq!(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(&key).as_ptr(), wide(name).as_ptr(), REG_SZ, value.as_ptr().cast(), bytes) }, 0);
    };
    let shown = || {
        let mut value = [0u16; 64];
        let mut bytes = size_of_val(&value) as u32;
        let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(&key).as_ptr(), wide("DisplayVersion").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), value.as_mut_ptr().cast(), &mut bytes) };
        (status == 0).then(|| String::from_utf16_lossy(&value[..bytes as usize / 2 - 1]))
    };
    let program = std::env::current_exe().unwrap();
    show_installed_version(&key, &program, "0.2.0");
    assert_eq!(shown(), None);
    set("DisplayVersion", "0.1.0");
    set("InstallLocation", &format!("{}\\", std::env::temp_dir().display()));
    show_installed_version(&key, &program, "0.2.0");
    assert_eq!(shown().as_deref(), Some("0.1.0"));
    set("InstallLocation", &format!("{}\\", program.parent().unwrap().display()));
    show_installed_version(&key, &program, "0.2.0");
    assert_eq!(shown().as_deref(), Some("0.2.0"));
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&key).as_ptr()) };
}
