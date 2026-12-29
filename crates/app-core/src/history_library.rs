//! One connection for work that belongs together: the open library, or saving a capture.
//!
//! Opening costs far more than reading one page or one small picture, so it stays from
//! the first request until its owner is dropped. Nothing is opened before that.

use super::HistoryEntry;
use anyhow::Result;
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, atomic::AtomicBool},
};

/// Use and drop it on a worker: the first request opens the database, the last drop closes it.
pub struct HistoryLibrary {
    database: PathBuf,
    connection: Mutex<Option<Connection>>,
}

impl HistoryLibrary {
    pub fn new(database: PathBuf) -> Self {
        Self {
            database,
            connection: Mutex::new(None),
        }
    }

    pub fn database(&self) -> &Path {
        &self.database
    }

    /// Opens the connection now. Operations that use their own meanwhile open faster and leave
    /// writing back the journal to the last connection.
    pub fn keep_open(&self) -> Result<()> {
        self.with(|_| Ok(()))
    }

    /// Only database work belongs in `work`; other requests wait for it.
    pub(super) fn with<T>(&self, work: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut slot = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Taken out while in use, so a failed or canceled request leaves none behind.
        let mut connection = match slot.take() {
            Some(connection) => connection,
            None => super::open(&self.database)?,
        };
        let result = work(&mut connection)?;
        *slot = Some(connection);
        Ok(result)
    }

    /// Like [`super::save_capture_with_history_policy`].
    pub fn save_capture(
        &self,
        image: &crate::CapturedImage,
        destination: &Path,
        policy: crate::CaptureFormatPolicy,
        cancelled: impl Fn() -> bool,
    ) -> Result<super::CaptureSaveOutcome> {
        super::save::save_capture(self, image, destination, policy, cancelled)
    }

    /// Like [`super::search_capture_history`].
    pub fn search(
        &self,
        before: Option<i64>,
        filter: super::HistoryFilter,
        query: &str,
        cancel: Arc<AtomicBool>,
    ) -> Result<Vec<HistoryEntry>> {
        super::search_with(before, filter, query, cancel, |work| self.with(work))
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    #[test]
    fn one_connection_serves_the_library_and_sees_other_writers() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shotlet-library-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root)?;
        let database = root.join("history.sqlite3");
        let add = |name: &str| -> Result<()> {
            let path = root.join(name);
            image::RgbaImage::new(8, 8).save(&path)?;
            record_saved_capture(&database, &path)
        };
        let library = HistoryLibrary::new(database.clone());
        assert!(!database.exists(), "nothing is opened early");
        let find = |query: &str| library.search(None, HistoryFilter::All, query, Default::default());
        let is_open = || library.connection.lock().unwrap().is_some();

        add("first.png")?;
        assert_eq!(find("first")?.len(), 1);
        library.with(|connection| Ok(connection.execute_batch("CREATE TEMP TABLE same(x);")?))?;
        add("second.png")?;
        assert_eq!(find("")?.len(), 2, "written over another connection");

        // The time limit of a search must not stop later work on the same connection.
        std::thread::sleep(Duration::from_millis(300));
        let entry = find("second")?.remove(0);
        std::thread::sleep(Duration::from_millis(300));
        library.with(|connection| {
            connection.query_row(
                "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<20000)
                 SELECT count(*) FROM n",
                [],
                |_| Ok(()),
            )?;
            Ok(())
        })?;
        load_history_picture(Some(&library), &entry, || false)?;
        library.with(|connection| Ok(connection.execute_batch("SELECT x FROM temp.same;")?))?;

        let canceled = Arc::new(AtomicBool::new(true));
        assert!(library.search(None, HistoryFilter::All, "", canceled).is_err());
        assert!(library.with(|_| -> Result<()> { anyhow::bail!("fixture") }).is_err());
        assert!(!is_open(), "a failed request keeps no connection");
        assert_eq!(find("")?.len(), 2);
        assert!(is_open());

        drop(library);
        assert!(!root.join("history.sqlite3-wal").exists(), "closed");
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
