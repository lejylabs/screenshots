//! Taking entries out of the library so that they can be put back.

use super::{HistoryEntry, details, history_entry, open_existing};
use anyhow::{Context, Result, ensure};
use rusqlite::{OptionalExtension, params};
use std::path::Path;

/// What the library knew about an image. The stored small picture is made again when needed.
#[derive(Clone)]
pub struct RemovedCapture {
    pub entry: HistoryEntry,
    source: String,
    thumbnail_path: Option<String>,
}

fn check(count: usize) -> Result<()> {
    ensure!((1..=100).contains(&count), "Select 1 to 100 history entries");
    Ok(())
}

/// Removes all of them or none and returns what was there. Image files are never touched.
pub fn remove_history_captures(database: &Path, ids: &[i64]) -> Result<Vec<RemovedCapture>> {
    check(ids.len())?;
    ensure!(ids.iter().all(|id| *id > 0), "Invalid history entry ID");
    let mut connection = open_existing(database)?;
    let transaction = connection.transaction()?;
    let mut removed = Vec::with_capacity(ids.len());
    for id in ids {
        let found = transaction
            .query_row(
                "SELECT id,file_path,width,height,created_at,mime_type,file_size,source,thumbnail_path
                 FROM captures WHERE id=?1",
                [id],
                |row| Ok((history_entry(row)?, row.get(7)?, row.get(8)?)),
            )
            .optional()?;
        let Some((mut entry, source, thumbnail_path)) = found else {
            continue;
        };
        details::attach(&transaction, std::slice::from_mut(&mut entry))?;
        transaction.execute("DELETE FROM captures WHERE id=?1", [id])?;
        removed.push(RemovedCapture { entry, source, thumbnail_path });
    }
    transaction.commit()?;
    Ok(removed)
}

/// Puts removed entries back in their old place, all or none. An image that was added again in
/// the meantime stays as it is now. Returns the entries that came back.
pub fn restore_history_captures(database: &Path, removed: &[RemovedCapture]) -> Result<Vec<HistoryEntry>> {
    check(removed.len())?;
    let mut connection = open_existing(database)?;
    let transaction = connection.transaction()?;
    let mut restored = Vec::new();
    for RemovedCapture { entry, source, thumbnail_path } in removed {
        let path = entry.path.to_str().context("Invalid image path")?;
        // A newer image may have got the number of the last entry.
        let taken: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM captures WHERE id=?1)",
            [entry.id],
            |row| row.get(0),
        )?;
        let added = transaction.execute(
            "INSERT INTO captures(id,file_path,thumbnail_path,mime_type,width,height,file_size,created_at,source)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(file_path) DO NOTHING",
            params![
                (!taken).then_some(entry.id),
                path,
                thumbnail_path,
                entry.mime_type,
                entry.width,
                entry.height,
                i64::try_from(entry.bytes)?,
                entry.created_at,
                source
            ],
        )?;
        if added == 1 {
            let id = transaction.query_row(
                "SELECT id FROM captures WHERE file_path=?1",
                [path],
                |row| row.get(0),
            )?;
            if entry.details != details::CaptureDetails::default() {
                details::write(&transaction, id, &entry.details)?;
            }
            restored.push(HistoryEntry { id, ..entry.clone() });
        }
    }
    transaction.commit()?;
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn removed_entries_return_unchanged_and_never_replace_newer_ones() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shotlet-undo-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root)?;
        let database = root.join("history.sqlite3");
        let add = |name: &str| -> Result<PathBuf> {
            let path = root.join(name);
            image::RgbaImage::new(2, 3).save(&path)?;
            record_saved_capture(&database, &path)?;
            Ok(path)
        };
        add("a.png")?;
        add("b.png")?;
        let last = add("c.png")?;
        let page = || capture_history_page(&database, None);
        let before: Vec<_> = page()?.into_iter().map(|entry| (entry.id, entry.path)).collect();
        set_capture_tags(&database, before[0].0, "tax")?;

        let removed = remove_history_captures(&database, &[before[0].0, before[1].0, 999])?;
        assert_eq!(removed.len(), 2);
        assert_eq!(page()?.len(), 1);
        assert!(last.exists(), "files stay");
        assert_eq!(restore_history_captures(&database, &removed)?.len(), 2);
        let after: Vec<_> = page()?.into_iter().map(|entry| (entry.id, entry.path)).collect();
        assert_eq!(before, after);
        let found =
            search_capture_history(&database, None, HistoryFilter::All, "tax", Default::default())?;
        assert_eq!(found.len(), 1);
        assert_eq!(restore_history_captures(&database, &removed)?.len(), 0, "they are there already");

        // The next image reuses the number of a removed last entry.
        let removed = remove_history_captures(&database, &[before[0].0])?;
        let newer = add("d.png")?;
        assert_eq!(restore_history_captures(&database, &removed)?.len(), 1);
        let paths: Vec<_> = page()?.into_iter().map(|entry| entry.path).collect();
        assert!(paths.contains(&newer) && paths.contains(&last));
        assert!(remove_history_captures(&database, &[]).is_err());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
