//! Library commands across page boundaries and interrupted commits, on private files only.
#![cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]

#[path = "support/history.rs"]
mod history;
mod support;

use history::{Library, png};
use serde_json::{Value, json};
use std::{ffi::OsStr, path::Path};
use support::{Fixture, read, text};

fn arguments<T: AsRef<OsStr>>(values: &[T]) -> Vec<&dyn AsRef<OsStr>> {
    values.iter().map(|value| value as &dyn AsRef<OsStr>).collect()
}

#[test]
fn pages_trash_restore_purge_and_retention_survive_interrupted_commits() {
    let f = Fixture::new("history-lifecycle");
    let library = Library::new(&f, "history.sqlite3");
    let [inputs, exported, trash] = ["inputs", "exports", "trash"].map(|name| f.directory(name));
    let original = png(&f.path("pixels.png"));
    let files: Vec<_> = (1..=25)
        .map(|index| inputs.join(format!("source-{index:02}.png")))
        .collect();
    for file in &files {
        std::fs::write(file, &original).unwrap();
    }

    // Import, identities and export cross the 20-row page boundary.
    assert_eq!(library.run("import", &arguments(&files))[0]["added"], 25);
    assert_eq!(library.query::<i64>("PRAGMA user_version", []), [10]);
    let indexed = &library.run("index-identities", &[])[0];
    assert_eq!(indexed["complete"], true);
    assert_eq!(indexed["checked"], 25);
    assert_eq!(indexed["remaining"], 0);
    assert!(files.iter().all(|file| read(file) == original));
    let ids = library.ids();
    let mut export = arguments(&ids);
    export.splice(0..0, [&exported as &dyn AsRef<OsStr>, &"original"]);
    assert_eq!(library.run("export", &export)[0]["exported"], 25);
    let exports_unchanged = || {
        files
            .iter()
            .all(|file| read(exported.join(file.file_name().unwrap())) == original)
    };
    assert!(exports_unchanged());

    // Rename, then transfer away and back; another volume is used where one is certain.
    let renamed = inputs.join("renamed.png");
    assert_eq!(library.run("move", &[&ids[0], &renamed])[0]["status"], "moved");
    assert!(!files[0].exists() && read(&renamed) == original);
    let shared_memory = Path::new("/dev/shm");
    let other = if cfg!(target_os = "linux") && shared_memory.is_dir() {
        Fixture(shared_memory.join(format!("screenshots-transfer-{}", uuid::Uuid::new_v4())))
    } else {
        Fixture(f.path("other-volume"))
    };
    std::fs::create_dir(&other.0).unwrap();
    let away = other.path("transferred.png");
    assert_eq!(library.run("transfer", &[&ids[0], &away])[0]["status"], "transferred");
    assert!(!renamed.exists() && read(&away) == original);
    assert_eq!(library.run("transfer", &[&ids[0], &files[0]])[0]["status"], "transferred");
    assert!(!away.exists() && read(&files[0]) == original);

    // Trash all rows and page through them.
    let mut selected = arguments(&ids);
    selected.insert(0, &trash);
    let outcomes = library.run("trash", &selected);
    assert_eq!(outcomes.len(), 26);
    assert_eq!(outcomes[25]["trashed"], 25);
    assert!(files.iter().all(|file| !file.exists()));
    let first = library.run("trash-list", &[]).remove(0);
    let cursor = match &first["next_cursor"] {
        Value::String(cursor) => cursor.clone(),
        cursor => cursor.to_string(),
    };
    let second = library.run("trash-list", &[&cursor]).remove(0);
    let page = |value: &Value| value["entries"].as_array().unwrap().clone();
    assert_eq!((page(&first).len(), &first["has_more"]), (20, &json!(true)));
    assert_eq!((page(&second).len(), &second["has_more"]), (5, &json!(false)));
    let entries = [page(&first), page(&second)].concat();
    let trashed = |index: usize| Path::new(text(&entries[index]["trash_path"])).to_owned();
    assert!((0..25).all(|index| read(trashed(index)) == original));

    // An alias that the filesystem resolves to a trashed file cannot be imported again.
    let owned = trashed(0);
    let name = text(&json!(owned.file_name().unwrap().to_str().unwrap())).to_owned();
    for alias in [name.to_uppercase(), name.replacen('s', "\u{17f}", 1)] {
        let alias = owned.with_file_name(alias);
        if alias.exists() {
            library.fail("import", &[&alias]);
        } else {
            std::fs::write(&alias, &original).unwrap();
            library.run("import", &[&alias]);
            library.run("remove", &[&library.ids()[0]]);
            assert_eq!(read(&alias), original);
        }
    }
    let restored = library
        .run("restore", &[&text(&entries[0]["trash_id"])])
        .remove(0);
    let restored_path = Path::new(text(&restored["destination_path"])).to_owned();
    let restored_id = restored["capture_id"].to_string();
    assert_eq!(read(&restored_path), original);

    // Metadata of a trashed file that went missing still reserves its path.
    let reserved = trashed(2);
    let upper = reserved.with_file_name(
        reserved.file_name().unwrap().to_str().unwrap().to_uppercase(),
    );
    let mut destinations = vec![reserved.clone()];
    if upper.exists() {
        destinations.push(upper);
    }
    let parked = reserved.with_file_name(".fixture-preserved-trash.png");
    std::fs::rename(&reserved, &parked).unwrap();
    for destination in &destinations {
        for action in ["move", "transfer"] {
            library.fail(action, &[&restored_id, destination]);
        }
        library.fail("restore", &[&text(&entries[3]["trash_id"]), destination]);
        assert!(!reserved.exists() && library.pending().is_null());
        assert_eq!(read(&restored_path), original);
        assert_eq!(read(trashed(3)), original);
    }
    std::fs::rename(&parked, &reserved).unwrap();

    // A changed trash file is never purged.
    let victim = trashed(1);
    let victim_id = text(&entries[1]["trash_id"]);
    std::fs::write(&victim, b"preserve user modification").unwrap();
    library.fail("purge", &[&victim_id]);
    assert_eq!(read(&victim), b"preserve user modification");
    assert!(library.pending().is_null());
    std::fs::write(&victim, &original).unwrap();
    assert_eq!(library.run("purge", &[&victim_id]).last().unwrap()["purged"], 1);
    assert!(!victim.exists());

    // Interrupted trash commit.
    library.sql("CREATE TRIGGER fixture_trash BEFORE INSERT ON history_trash BEGIN SELECT RAISE(ABORT,'fixture'); END");
    library.fail("trash", &[&trash, &restored_id]);
    let operation = library.pending();
    assert_eq!(operation["kind"], "trash");
    assert!(!Path::new(text(&operation["source_path"])).exists());
    assert_eq!(read(text(&operation["destination_path"])), original);
    library.sql("DROP TRIGGER fixture_trash");
    let finish = |operation: &Value, choice: &str| {
        library
            .run("recover-file", &[&text(&operation["operation_id"]), &choice])
            .remove(0)
    };
    assert_eq!(finish(&operation, "finish")["status"], "trashed");

    // Interrupted purge commit.
    let oldest = || {
        library
            .query::<String>("SELECT trash_id FROM history_trash ORDER BY sequence LIMIT 1", [])
            .remove(0)
    };
    library.sql("CREATE TRIGGER fixture_purge BEFORE DELETE ON history_trash BEGIN SELECT RAISE(ABORT,'fixture'); END");
    library.fail("purge", &[&oldest()]);
    let operation = library.pending();
    assert_eq!(operation["kind"], "purge");
    for path in ["source_path", "destination_path"] {
        assert!(!Path::new(text(&operation[path])).exists());
    }
    library.sql("DROP TRIGGER fixture_purge");
    assert_eq!(finish(&operation, "finish")["status"], "purged");

    // A copy whose fingerprint never reached the journal is kept on cancel.
    let restored = library.run("restore", &[&oldest()]).remove(0);
    let restored_path = Path::new(text(&restored["destination_path"])).to_owned();
    let restored_id = restored["capture_id"].to_string();
    let destination = inputs.join("interrupted-transfer.png");
    library.sql("CREATE TRIGGER fixture_copy BEFORE UPDATE ON pending_file_move WHEN json_extract(new.payload,'$.destination_stamp') IS NOT NULL BEGIN SELECT RAISE(ABORT,'fixture'); END");
    library.fail("transfer", &[&restored_id, &destination]);
    let operation = library.pending();
    let payload = library.query::<String>("SELECT payload FROM pending_file_move", []);
    let payload: Value = serde_json::from_str(&payload[0]).unwrap();
    let stage = Path::new(text(&payload["action"]["stage_path"])).to_owned();
    assert_eq!(operation["kind"], "transfer");
    assert!(read(&restored_path) == original && read(&stage) == original);
    assert!(!destination.exists());
    library.sql("DROP TRIGGER fixture_copy");
    let canceled = finish(&operation, "cancel");
    let preserved = Path::new(text(&canceled["preserved_path"])).canonicalize().unwrap();
    assert_eq!(preserved, stage.canonicalize().unwrap());
    assert!(read(&restored_path) == original && read(&stage) == original);

    // Retention previews change nothing and stop at a changed file.
    library.sql("UPDATE captures SET source='capture',created_at='2020-01-01T00:00:00Z'");
    let policy = f.path("retention.json");
    let write_policy = |value: Value| std::fs::write(&policy, value.to_string()).unwrap();
    write_policy(json!({"version":1,"trash_directory":trash.to_str().unwrap(),"capture_days":30,"limit":100}));
    let preview = library.run("retention", &[&policy, &"preview"]).remove(0);
    assert_eq!(preview["capture_ids"], json!([restored["capture_id"]]));
    assert!(restored_path.exists());
    let report = library.run("retention", &[&policy, &"apply"]).remove(0);
    assert_eq!(report["outcomes"].as_array().unwrap().len(), 1);
    assert!(report["failure"].is_null() && !restored_path.exists());
    library.sql("UPDATE history_trash SET trashed_at='2020-01-01T00:00:00Z',payload=json_set(payload,'$.trashed_at','2020-01-01T00:00:00Z')");
    write_policy(json!({"version":1,"purge_days":7,"limit":100}));
    let preview = library.run("retention", &[&policy, &"preview"]).remove(0);
    let due = preview["trash_ids"].as_array().unwrap();
    let payload = library.query::<String>(
        "SELECT payload FROM history_trash WHERE trash_id=?",
        [text(&due[0])],
    );
    let payload: Value = serde_json::from_str(&payload[0]).unwrap();
    let victim = Path::new(text(&payload["trash_path"])).to_owned();
    std::fs::write(&victim, b"preserve changed retention file").unwrap();
    let report = library.fail("retention", &[&policy, &"apply"]).remove(0);
    assert!(!report["failure"].is_null());
    assert_eq!(report["outcomes"], json!([]));
    assert_eq!(read(&victim), b"preserve changed retention file");
    std::fs::write(&victim, &original).unwrap();
    let report = library.run("retention", &[&policy, &"apply"]).remove(0);
    assert!(report["failure"].is_null());
    assert_eq!(report["outcomes"].as_array().unwrap().len(), due.len());
    assert_eq!(library.query::<i64>("SELECT count(*) FROM history_trash", []), [0]);
    assert!(library.pending().is_null());

    // Reconciling missing files is all-or-nothing and never removes an existing image.
    let missing: Vec<_> = (0..25)
        .map(|index| inputs.join(format!("missing-{index:02}.png")))
        .collect();
    for file in &missing {
        std::fs::write(file, &original).unwrap();
    }
    library.run("import", &arguments(&missing));
    let ids = library.ids();
    for file in &missing[1..] {
        std::fs::remove_file(file).unwrap();
    }
    library.fail("remove-missing", &arguments(&ids));
    assert_eq!(library.ids().len(), 25);
    assert_eq!(library.run("remove-missing", &arguments(&ids[1..]))[0]["removed"], 24);
    assert_eq!(library.run("remove", &[&ids[0]])[0]["removed"], 1);
    assert_eq!(read(&missing[0]), original);
    assert!(exports_unchanged());
    f.no_user_state();
}

#[test]
fn interrupted_rename_keeps_its_journal_until_finish_or_cancel() {
    const ROW: &str = "SELECT json_array(id,file_path,thumbnail_path,mime_type,width,height,file_size,created_at,source) FROM captures";
    let f = Fixture::new("history-rename");
    let library = Library::new(&f, "history.sqlite3");
    let source = f.path("source.png");
    let original = png(&source);
    assert_eq!(library.run("import", &[&source])[0]["added"], 1);
    let id = library.ids().remove(0);
    let row = || -> Value { serde_json::from_str(&library.query::<String>(ROW, [])[0]).unwrap() };
    let expect = |before: &Value, path: &Path| {
        let mut expected = before.clone();
        expected[1] = json!(path.to_str().unwrap());
        expected[2] = Value::Null;
        assert_eq!(row(), expected);
    };
    #[cfg(unix)]
    let identity = |path: &Path| {
        use std::os::unix::fs::MetadataExt;
        let metadata = path.metadata().unwrap();
        (metadata.dev(), metadata.ino())
    };
    #[cfg(unix)]
    let inode = identity(&source);

    let before = row();
    let mut current = f.path("renamed.png");
    library.run("move", &[&id, &current]);
    expect(&before, &current);
    let found = library.query::<i64>(
        "SELECT rowid FROM captures_search WHERE captures_search MATCH 'renamed'",
        [],
    );
    assert_eq!(found, [id.parse::<i64>().unwrap()]);

    for choice in ["finish", "cancel"] {
        let before = row();
        let target = f.path(&format!("recover-{choice}.png"));
        library.sql("CREATE TRIGGER fixture_move BEFORE UPDATE OF file_path ON captures BEGIN SELECT RAISE(ABORT,'fixture'); END");
        let failed = library.output("move", &[&id, &target]);
        assert!(!failed.status.success() && failed.stdout.is_empty());
        assert!(!current.exists() && read(&target) == original);
        assert_eq!(row(), before);
        let pending = library.pending();
        assert_eq!(pending["capture_id"].to_string(), id);
        let operation = text(&pending["operation_id"]).to_owned();
        assert!(String::from_utf8_lossy(&failed.stderr).contains(&operation));
        assert_eq!(library.pending(), pending);
        assert_eq!(row(), before);
        library.sql("DROP TRIGGER fixture_move");
        if choice == "cancel" {
            // Recovery itself never performs this rename.
            std::fs::rename(&target, &current).unwrap();
        }
        let recovered = library.run("recover-move", &[&operation, &choice]).remove(0);
        if choice == "finish" {
            assert_eq!(recovered["status"], "moved");
            assert!(!current.exists());
            current = target;
            expect(&before, &current);
        } else {
            assert_eq!(recovered["status"], "canceled");
            assert!(!target.exists());
            assert_eq!(row(), before);
        }
        assert!(library.pending().is_null());
        library.fail("recover-move", &[&operation, &choice]);
        assert_eq!(read(&current), original);
        #[cfg(unix)]
        assert_eq!(identity(&current), inode);
    }
    f.no_user_state();
}
