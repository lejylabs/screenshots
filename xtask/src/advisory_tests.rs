//! Synthetic provenance controls; no Cargo, network, native API or account.
//! Port of the former `scripts/test-vendored-advisory-view.py`.
use super::*;
use screenshots_install::TempDir;

const ORIGINAL: &[u8] = b"pub const VALUE: u8 = 1;\n";
const PATCHED: &[u8] = b"pub const VALUE: u8 = 2;\n";
const MANIFEST: &[u8] = b"[package]\nname=\"vendored\"\nversion=\"1.2.3\"\n";
const POLICY: &str = r#"
[graph]
targets = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin", "x86_64-apple-darwin"]
all-features = false
no-default-features = false
features = []
exclude-dev = true
exclude-unpublished = false
exclude = []
[advisories]
db-path = "unused"
db-urls = ["https://github.com/RustSec/advisory-db"]
unmaintained = "all"
unsound = "all"
yanked = "deny"
ignore = []
unused-ignored-advisory = "deny"
"#;

struct Fixture {
    _owned: TempDir,
    root: PathBuf,
    folder: PathBuf,
    archive: Vec<u8>,
    metadata: Value,
    selection: Value,
    provenance: Value,
    policy: toml::Table,
    database: PathBuf,
}
fn tar_gz(members: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = archive::TarWriter::new(archive::gzip_writer(&mut out, 0));
    for (name, body) in members {
        writer.file(name, 0o644, 0, &mut &body[..], body.len() as u64).unwrap();
    }
    writer.finish().unwrap().finish().unwrap();
    out
}
impl Fixture {
    fn new() -> Self {
        let owned = TempDir::new("screenshots-policy-test-").unwrap();
        let root = owned.path().to_path_buf();
        let folder = root.join("vendor/vendored");
        fs::create_dir_all(folder.join("src")).unwrap();
        fs::write(folder.join("Cargo.toml"), MANIFEST).unwrap();
        fs::write(folder.join("src/lib.rs"), PATCHED).unwrap();
        let archive = tar_gz(&[("vendored-1.2.3/Cargo.toml", MANIFEST), ("vendored-1.2.3/src/lib.rs", ORIGINAL)]);
        let url = |p: &Path| format!("path+file://{}", p.display());
        let app = format!("{}#app@0.1.0", url(&root.join("app")));
        let vendor = format!("{}#vendored@1.2.3", url(&folder));
        let metadata = json!({"workspace_root": root, "workspace_members": [app],
            "packages": [
                {"id": app, "name": "app", "version": "0.1.0", "source": null, "manifest_path": root.join("app").join("Cargo.toml"), "features": {}},
                {"id": vendor, "name": "vendored", "version": "1.2.3", "source": null, "manifest_path": folder.join("Cargo.toml"), "features": {"native": []}}],
            "resolve": {"nodes": [{"id": app, "deps": [{"pkg": vendor}], "features": []}, {"id": vendor, "deps": [], "features": ["native"]}]}});
        let mut selection = serde_json::Map::new();
        for p in metadata["packages"].as_array().unwrap() {
            let id = s(p, "id");
            selection.insert(format!("{} {} {}", s(p, "name"), s(p, "version"), id.rsplit_once('#').unwrap().0), json!({"licenses": ["MIT"]}));
        }
        let entry = json!({"name": "vendored", "version": "1.2.3", "path": "vendor/vendored",
            "published_archive_sha256": sha_bytes(&archive), "published_manifest_sha256": sha_bytes(MANIFEST),
            "published_checksum_api": "https://crates.io/api/v1/crates/vendored/1.2.3", "local_source": source_tree(&folder).unwrap()});
        let provenance = json!({"version": 1, "scope": "synthetic", "first_party": [{"name": "app", "manifest": "app/Cargo.toml"}],
                                "packages": [entry]});
        let database = root.join("databases");
        fs::create_dir_all(&database).unwrap();
        Fixture { _owned: owned, root, folder, archive, metadata, selection: Value::Object(selection), provenance, policy: POLICY.parse().unwrap(), database }
    }
    fn prepare_limited(&self, unpacked: u64) -> Result<(Value, String, Value)> {
        let archive = self.archive.clone();
        prepare_bounded(&self.metadata, &self.selection, &self.provenance, &self.root, &self.policy, &self.database, &move |_| Ok(archive.clone()), unpacked)
    }
    fn prepare(&self) -> Result<(Value, String, Value)> {
        self.prepare_limited(MAX_UNPACKED)
    }
}
fn fails(result: Result<impl Sized>, text: &str) {
    match result {
        Ok(_) => panic!("expected failure containing {text:?}"),
        Err(error) => assert!(format!("{error:#}").contains(text), "{error:#} does not contain {text:?}"),
    }
}

#[test]
fn only_advisory_identity_changes() {
    let f = Fixture::new();
    let snapshot = f.metadata.clone();
    let (mut projected, policy, report) = f.prepare().unwrap();
    assert_eq!(f.metadata, snapshot);
    assert!(projected["packages"][0]["source"].is_null());
    assert_eq!(projected["packages"][1]["source"], SPARSE_IDENTITY);
    projected["packages"][1]["source"] = Value::Null;
    assert_eq!(projected, snapshot);
    assert_eq!(report["selected_packages"], 2);
    assert!(policy.contains("ignore = []"));
    let probe: toml::Table = index_probe(report["mapped_vendor_packages"].as_array().unwrap()).parse().unwrap();
    assert_eq!(toml_json(&probe["dependencies"]).unwrap(), json!({"vendored": "=1.2.3"}));
}
#[test]
fn missing_mapping_is_failure() {
    let mut f = Fixture::new();
    f.provenance["packages"] = json!([]);
    fails(f.prepare(), "no verified published base");
}
#[test]
fn wrong_archive_fails_before_projection() {
    let mut f = Fixture::new();
    f.archive.extend_from_slice(b"changed");
    fails(f.prepare(), "archive checksum");
}
#[test]
fn unpacked_archive_extent_is_bounded() {
    fails(Fixture::new().prepare_limited(1024), "expanded-byte budget");
}
#[test]
fn changed_local_source_is_failure() {
    let f = Fixture::new();
    fs::write(f.folder.join("src/lib.rs"), ORIGINAL).unwrap();
    fails(f.prepare(), "fingerprint changed");
}
#[test]
fn selection_cannot_drop_first_party() {
    let mut f = Fixture::new();
    let key = f.selection.as_object().unwrap().keys().find(|k| k.starts_with("app ")).unwrap().clone();
    f.selection.as_object_mut().unwrap().remove(&key);
    fails(f.prepare(), "first-party roots");
}
#[test]
fn changed_selected_listing_is_failure() {
    let f = Fixture::new();
    let mut after = f.selection.clone();
    let first = after.as_object().unwrap().keys().next().unwrap().clone();
    after.as_object_mut().unwrap().remove(&first);
    fails(verify_selection(&f.selection, &after), "listing differs");
    verify_selection(&f.selection, &f.selection).unwrap();
}
#[test]
fn unknown_provenance_fields_fail() {
    let mut f = Fixture::new();
    f.provenance["skip"] = true.into();
    fails(f.prepare(), "Unknown provenance");
}
#[cfg(unix)]
#[test]
fn symlink_source_is_failure() {
    let f = Fixture::new();
    std::os::unix::fs::symlink(f.folder.join("Cargo.toml"), f.folder.join("link")).unwrap();
    fails(f.prepare(), "symlink");
}
#[test]
fn duplicate_json_is_failure() {
    fails(parse_json(br#"{"version":1,"version":2}"#), "duplicate");
}
