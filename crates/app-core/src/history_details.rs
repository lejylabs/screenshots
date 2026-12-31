//! What a capture showed and how the user tagged it, for finding it again.
//!
//! These rows live in their own table outside the numbered schema: a version that does not know
//! them ignores the table, so going back to an older version keeps working.

use super::HistoryEntry;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

const TABLE: &str = "CREATE TABLE IF NOT EXISTS capture_details(
        capture_id INTEGER PRIMARY KEY,
        title TEXT NOT NULL DEFAULT '', app TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '',
        words TEXT NOT NULL DEFAULT '');
    CREATE TRIGGER IF NOT EXISTS capture_details_delete AFTER DELETE ON captures
        BEGIN DELETE FROM capture_details WHERE capture_id=old.id; END;";
const MAX_TAGS: usize = 12;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureDetails {
    pub title: Box<str>,
    pub app: Box<str>,
    /// Separated by a comma and a space.
    pub tags: Box<str>,
}

pub(super) fn ensure_table(connection: &Connection) -> Result<()> {
    Ok(connection.execute_batch(TABLE)?)
}

pub(super) fn attach(connection: &Connection, entries: &mut [HistoryEntry]) -> Result<()> {
    let mut query =
        connection.prepare("SELECT title,app,tags FROM capture_details WHERE capture_id=?1")?;
    for entry in entries {
        let details = query
            .query_row([entry.id], |row| {
                Ok(CaptureDetails {
                    title: row.get(0)?,
                    app: row.get(1)?,
                    tags: row.get(2)?,
                })
            })
            .optional()?;
        entry.details = details.unwrap_or_default();
    }
    Ok(())
}

/// Entries whose title, program or tags contain every word; newest first.
pub(super) fn search(
    connection: &Connection,
    before: i64,
    source: Option<&str>,
    query: &str,
) -> Result<Vec<HistoryEntry>> {
    // One row per capture: small enough to read through, and it finds words in any place.
    let words = serde_json::to_string(
        &query
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_lowercase)
            .collect::<Vec<_>>(),
    )?;
    let mut query = connection.prepare(
        "SELECT c.id,c.file_path,c.width,c.height,c.created_at,c.mime_type,c.file_size
         FROM capture_details d JOIN captures c ON c.id=d.capture_id
         WHERE d.capture_id<?1 AND (?2 IS NULL OR c.source=?2)
         AND NOT EXISTS(SELECT 1 FROM json_each(?3) WHERE instr(d.words,value)=0)
         ORDER BY d.capture_id DESC LIMIT 21",
    )?;
    let rows = query.query_map(params![before, source, words], super::history_entry)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn short(text: &str, most: usize) -> String {
    text.chars()
        .filter(|ch| !ch.is_control())
        .take(most)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub(super) fn write(connection: &Connection, id: i64, details: &CaptureDetails) -> Result<()> {
    let words = [&details.title, &details.app, &details.tags]
        .map(|text| text.to_lowercase())
        .join("\n");
    connection.execute(
        "INSERT INTO capture_details(capture_id,title,app,tags,words) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(capture_id) DO UPDATE SET title=?2,app=?3,tags=?4,words=?5",
        params![id, details.title, details.app, details.tags, words],
    )?;
    Ok(())
}

fn read(connection: &Connection, id: i64) -> Result<CaptureDetails> {
    Ok(connection
        .query_row(
            "SELECT title,app,tags FROM capture_details WHERE capture_id=?1",
            [id],
            |row| {
                Ok(CaptureDetails {
                    title: row.get(0)?,
                    app: row.get(1)?,
                    tags: row.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// Remembers the captured window of an entry that was just saved.
pub fn record_capture_window(
    library: &super::HistoryLibrary,
    path: &Path,
    title: &str,
    app: &str,
) -> Result<()> {
    library.with(|connection| record(connection, path, title, app))
}

fn record(connection: &mut Connection, path: &Path, title: &str, app: &str) -> Result<()> {
    let transaction = connection.transaction()?;
    let id = transaction
        .query_row(
            "SELECT id FROM captures WHERE file_path=?1",
            [path.to_str().context("Invalid image path")?],
            |row| row.get(0),
        )
        .optional()?
        .context("The image is not in the library")?;
    let details = CaptureDetails {
        title: short(title, 256).into(),
        app: short(app, 128).into(),
        ..read(&transaction, id)?
    };
    write(&transaction, id, &details)?;
    Ok(transaction.commit()?)
}

/// Replaces the tags and returns how they were saved.
pub fn set_capture_tags(database: &Path, id: i64, tags: &str) -> Result<Box<str>> {
    let mut list: Vec<String> = Vec::new();
    for tag in tags.split(',').map(|tag| short(tag, 40)) {
        let known = list.iter().any(|other| other.to_lowercase() == tag.to_lowercase());
        if !tag.is_empty() && !known {
            list.push(tag);
        }
    }
    ensure!(list.len() <= MAX_TAGS, "Use at most {MAX_TAGS} tags");
    let mut connection = super::open_existing(database)?;
    let transaction = connection.transaction()?;
    ensure!(
        transaction.query_row("SELECT EXISTS(SELECT 1 FROM captures WHERE id=?1)", [id], |row| {
            row.get::<_, bool>(0)
        })?,
        "The image is no longer in the library"
    );
    let details = CaptureDetails {
        tags: list.join(", ").into(),
        ..read(&transaction, id)?
    };
    write(&transaction, id, &details)?;
    transaction.commit()?;
    Ok(details.tags)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn windows_and_tags_are_found_again_and_leave_with_their_entry() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("shotlet-details-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root)?;
        let database = root.join("history.sqlite3");
        let paths = ["a.png", "b.png"].map(|name| root.join(name));
        for path in &paths {
            image::RgbaImage::new(2, 3).save(path)?;
            record_saved_capture(&database, path)?;
        }
        let library = HistoryLibrary::new(database.clone());
        record_capture_window(&library, &paths[0], "Übersicht – Rechnung\n", "Firefox")?;
        drop(library);
        let find = |text: &str| {
            search_capture_history(&database, None, HistoryFilter::All, text, Default::default())
        };
        let entry = find("firefox übers")?.pop().context("found by window")?;
        assert_eq!(entry.path, paths[0]);
        assert_eq!(&*entry.details.title, "Übersicht – Rechnung");
        let tags = set_capture_tags(&database, entry.id, " Steuer, steuer,, 2026 ")?;
        assert_eq!(&*tags, "Steuer, 2026");
        assert_eq!(find("STEUER firefox")?.len(), 1);
        assert_eq!(find("png")?.len(), 2, "each entry once");
        assert!(find("steuer missing")?.is_empty());
        assert!(set_capture_tags(&database, 99, "x").is_err());
        assert!(set_capture_tags(&database, entry.id, &["a", "b"].repeat(9).join(",")).is_ok());
        remove_history_entry(&database, entry.id)?;
        assert!(find("firefox")?.is_empty());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
