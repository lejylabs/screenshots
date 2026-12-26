//! Injected write, sync and publish failures. They prove recovery logic on private files,
//! not behavior on a physically full disk or after power loss.
#![cfg(target_os = "linux")]

#[path = "support/history.rs"]
mod history;
mod support;

use history::{Library, png};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use support::{Fixture, read, text};

fn preload(fixture: &Fixture) -> PathBuf {
    let library = fixture.path("fault_preload.so");
    let status = std::process::Command::new("rustc")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["--edition", "2024", "--crate-type", "cdylib", "-O", "-o"])
        .arg(&library)
        .arg("tests/fixtures/fault_preload.rs")
        .status()
        .unwrap();
    assert!(status.success());
    library
}

fn faults(library: &Path, mode: &str, log: &Path, extra: &[(&str, PathBuf)]) -> Vec<(String, PathBuf)> {
    let mut environment = vec![
        ("LD_PRELOAD".to_owned(), library.to_owned()),
        ("SCREENSHOTS_FAULT_MODE".to_owned(), mode.into()),
        ("SCREENSHOTS_FAULT_LOG".to_owned(), log.to_owned()),
    ];
    for (name, value) in extra {
        environment.push((format!("SCREENSHOTS_FAULT_{name}"), value.clone()));
    }
    environment
}

#[track_caller]
fn events(log: &Path) -> Vec<String> {
    let text = String::from_utf8(read(log)).unwrap();
    text.lines().map(str::to_owned).collect()
}

#[test]
fn failed_image_output_publishes_nothing_and_keeps_the_source() {
    let f = Fixture::new("image-faults");
    let library = preload(&f);
    let input = f.path("input.png");
    // Incompressible pixels keep the output far above the 4096 bytes allowed before the fault.
    let mut state = 42u32;
    image::RgbImage::from_fn(256, 128, |_, _| {
        image::Rgb([(); 3].map(|()| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        }))
    })
    .save(&input)
    .unwrap();
    let source = read(&input);
    let recipe = f.path("recipe.json");
    let steps = json!({"version":1,"steps":[{"op":"crop","x":0,"y":0,"width":256,"height":128}]});
    std::fs::write(&recipe, steps.to_string()).unwrap();
    let workflow = |output: &Path, environment: Vec<(String, PathBuf)>| {
        let result = f
            .command()
            .arg("workflow")
            .args([&recipe, &input])
            .arg(output)
            .envs(environment)
            .output()
            .unwrap();
        assert_eq!(read(&input), source);
        result
    };

    for (mode, message) in [("enospc", "write rejected"), ("fsync", "file sync rejected")] {
        let folder = f.directory(mode);
        let log = f.path(&format!("{mode}.log"));
        let environment = faults(&library, mode, &log, &[("PREFIX", folder.join(".screenshots-"))]);
        let result = workflow(&folder.join("out.png"), environment);
        assert!(!result.status.success() && result.stdout.is_empty(), "{mode}");
        assert_eq!(events(&log)[0], message);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0, "{mode}");
    }
    let file = f.path("not-a-directory");
    std::fs::write(&file, b"unchanged").unwrap();
    let result = workflow(&file.join("out.png"), Vec::new());
    assert!(!result.status.success() && result.stdout.is_empty());
    assert_eq!(read(&file), b"unchanged");
    // Without a fault the same command succeeds, so the failures above are the injected ones.
    assert!(workflow(&f.path("out.png"), Vec::new()).status.success());
    f.no_user_state();
}

#[test]
fn failed_directory_sync_keeps_intent_until_recovery_can_sync() {
    let f = Fixture::new("history-faults");
    let preload = preload(&f);
    let [inputs, trash, output] = ["inputs", "trash", "output"].map(|name| f.directory(name));
    let mut library = Library::new(&f, "history.sqlite3");
    let file = inputs.join("source.png");
    let original = png(&file);
    let rejected = ["unlinked", "parent sync rejected"];

    // Purge fails between the real unlink and the directory sync, then once more on retry.
    library.run("import", &[&file]);
    let trashed = library.run("trash", &[&trash, &"1"]).remove(0);
    let log = f.path("purge.log");
    library.environment = faults(&preload, "after-unlink", &log, &[("PREFIX", ".screenshots-purge-".into())]);
    library.fail("purge", &[&text(&trashed["trash_id"])]);
    library.environment.clear();
    assert_eq!(events(&log), rejected);
    let operation = library.pending();
    let id = text(&operation["operation_id"]).to_owned();
    assert_eq!(operation["kind"], "purge");
    for path in ["source_path", "destination_path"] {
        assert!(!Path::new(text(&operation[path])).exists());
    }
    let log = f.path("purge-retry.log");
    library.environment = faults(&preload, "parent-sync", &log, &[("PARENT", trash.clone())]);
    library.fail("recover-file", &[&id, &"finish"]);
    library.environment.clear();
    assert!(events(&log).contains(&"parent sync rejected".into()));
    assert_eq!(library.pending()["operation_id"], id.as_str());
    assert_eq!(library.query::<i64>("SELECT count(*) FROM history_trash", []), [1]);
    library.run("recover-file", &[&id, &"finish"]);

    // An interrupted restore reserves its capture ID against a new import.
    std::fs::write(&file, &original).unwrap();
    library.run("import", &[&file]);
    let trashed = library.run("trash", &[&trash, &"1"]).remove(0);
    library.sql("CREATE TRIGGER fixture_restore BEFORE INSERT ON captures WHEN new.id>0 BEGIN SELECT RAISE(ABORT,'fixture'); END");
    library.fail("restore", &[&text(&trashed["trash_id"])]);
    let operation = library.pending();
    assert_eq!(operation["kind"], "restore");
    library.sql("DROP TRIGGER fixture_restore");
    let next = inputs.join("next.png");
    std::fs::write(&next, &original).unwrap();
    library.fail("import", &[&next]);
    assert!(library.ids().is_empty() && read(&next) == original);
    assert_eq!(library.pending(), operation);
    library.run("recover-file", &[&text(&operation["operation_id"]), &"finish"]);
    library.run("import", &[&next]);

    // Transfer fails after deleting the source; the verified copy stays.
    std::fs::write(&file, &original).unwrap();
    library.run("import", &[&file]);
    let destination = output.join("transferred.png");
    let log = f.path("transfer.log");
    library.environment = faults(&preload, "after-unlink", &log, &[("PREFIX", "source.png".into())]);
    library.fail("transfer", &[&"1", &destination]);
    library.environment.clear();
    assert_eq!(events(&log), rejected);
    let operation = library.pending();
    let id = text(&operation["operation_id"]).to_owned();
    assert_eq!(operation["kind"], "transfer");
    assert!(!file.exists() && read(&destination) == original);
    let log = f.path("transfer-retry.log");
    library.environment = faults(&preload, "parent-sync", &log, &[("PARENT", inputs)]);
    library.fail("recover-file", &[&id, &"finish"]);
    library.environment.clear();
    assert!(events(&log).contains(&"parent sync rejected".into()));
    assert_eq!(library.pending()["operation_id"], id.as_str());
    library.run("recover-file", &[&id, &"finish"]);
    assert!(library.pending().is_null() && read(&destination) == original);
    f.no_user_state();
}

#[test]
fn unpublished_transfer_stage_is_reserved_and_never_taken_from_another_row() {
    let f = Fixture::new("stage-faults");
    let preload = preload(&f);
    let [inputs, output] = ["inputs", "output"].map(|name| f.directory(name));
    for choice in ["finish", "cancel"] {
        let mut library = Library::new(&f, &format!("stage-{choice}.sqlite3"));
        let source = inputs.join(format!("stage-{choice}.png"));
        let other = inputs.join(format!("other-{choice}.png"));
        let original = png(&source);
        std::fs::write(&other, &original).unwrap();
        library.run("import", &[&source, &other]);
        let destination = output.join(format!("final-{choice}.png"));
        let log = f.path(&format!("stage-{choice}.log"));
        library.environment = faults(&preload, "stage-publish", &log, &[]);
        library.fail("transfer", &[&"1", &destination]);
        library.environment.clear();
        assert_eq!(events(&log), ["stage publish rejected"]);
        let operation = library.pending();
        let id = text(&operation["operation_id"]);
        let payload = library.query::<String>("SELECT payload FROM pending_file_move", []);
        let payload: Value = serde_json::from_str(&payload[0]).unwrap();
        let stage = Path::new(text(&payload["action"]["stage_path"])).to_owned();
        assert!(!payload["destination_stamp"].is_null() && read(&stage) == original);
        library.fail("import", &[&stage]);
        library.fail("relink", &[&"2", &stage]);
        assert!(read(&stage) == original && read(&other) == original);

        // Reproduce a row from an older version, which had no insert guards. They call functions
        // that only the app registers.
        const GUARDS: &str = "FROM sqlite_schema WHERE type='trigger' AND tbl_name='captures' AND sql LIKE '% INSERT ON captures%' AND sql LIKE '%screenshots\\_%(%' ESCAPE '\\'";
        let guards = library.query::<String>(&format!("SELECT sql {GUARDS}"), []);
        assert_eq!(guards.len(), 3);
        for name in library.query::<String>(&format!("SELECT name {GUARDS}"), []) {
            library.sql(&format!("DROP TRIGGER {name}"));
        }
        let mut adopted = stage.clone();
        if choice == "finish" {
            adopted = inputs.join("older-reference.png");
            std::os::unix::fs::symlink(&stage, &adopted).unwrap();
        }
        // Both names are plain ASCII, where the stored key hashes the uppercase name.
        let name = adopted.file_name().unwrap().to_str().unwrap().to_ascii_uppercase();
        let digest = Sha256::digest([b"screenshots-reservation-name-v1\0", name.as_bytes()].concat());
        let key: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        library
            .connection()
            .execute(
                "INSERT INTO captures(id,file_path,mime_type,width,height,file_size,created_at,source,reservation_name) VALUES(3,?,'image/png',3,2,?,'2020-01-01T00:00:00Z','import',?)",
                (adopted.to_str().unwrap(), original.len() as i64, format!("v1:{key}")),
            )
            .unwrap();
        for guard in guards {
            library.sql(&guard);
        }
        library.fail("recover-file", &[&id, &choice]);
        for path in [&adopted, &stage, &source] {
            assert_eq!(read(path), original);
        }
        assert_eq!(library.pending(), operation);
        library.run("remove", &[&"3"]);
        library.run("recover-file", &[&id, &choice]);
        let kept = if choice == "finish" { &destination } else { &source };
        assert_eq!(read(kept), original);
    }
    f.no_user_state();
}
