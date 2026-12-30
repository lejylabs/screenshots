//! Small pictures for the library, so opening it does not decode every full image again.
//!
//! They live next to the entries, outside the numbered schema like the capture details, and leave
//! with their entry. Backups do not contain them.

use super::{HistoryEntry, HistoryLibrary};
use anyhow::{Context, Result, ensure};
use image::{ImageFormat, RgbaImage};
use rusqlite::{Connection, OptionalExtension, params};
use std::{io::Cursor, path::Path, time::Duration};

const TABLE: &str = "CREATE TABLE IF NOT EXISTS capture_thumbnails(
        capture_id INTEGER PRIMARY KEY,
        file_size INTEGER NOT NULL, modified INTEGER NOT NULL, length_ms INTEGER,
        picture BLOB NOT NULL);
    CREATE TRIGGER IF NOT EXISTS capture_thumbnails_delete AFTER DELETE ON captures
        BEGIN DELETE FROM capture_thumbnails WHERE capture_id=old.id; END;";
/// Entries with a stored picture; the oldest leave first. With the limit per picture this is at
/// most 48 MiB, and usually a small part of it.
const MOST: u32 = 1000;
const MOST_BYTES: usize = 48 * 1024;
/// Larger lossless pictures are stored as JPEG when they have no transparency.
const LOSSLESS_BYTES: usize = 24 * 1024;

/// The length exists only for recordings.
pub type HistoryPicture = (RgbaImage, Option<Duration>);

pub(super) fn ensure_table(connection: &Connection) -> Result<()> {
    Ok(connection.execute_batch(TABLE)?)
}

/// For a copy of the database that leaves the app.
pub(crate) fn remove_all(connection: &Connection) -> Result<()> {
    let exists = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='capture_thumbnails')",
        [],
        |row| row.get::<_, bool>(0),
    )?;
    if exists && connection.execute("DELETE FROM capture_thumbnails", [])? > 0 {
        connection.execute_batch("VACUUM")?;
    }
    Ok(())
}

/// Size and time of the file, so a picture that was changed elsewhere is read again.
fn stamp(path: &Path) -> Result<(i64, i64)> {
    let metadata = path.metadata()?;
    let modified = metadata
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Ok((
        i64::try_from(metadata.len())?,
        i64::try_from(modified.as_nanos()).unwrap_or(i64::MAX),
    ))
}

fn encode(picture: &RgbaImage) -> Result<Option<Vec<u8>>> {
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, ImageFormat::WebP)?;
    let mut bytes = bytes.into_inner();
    if bytes.len() > LOSSLESS_BYTES && picture.pixels().all(|pixel| pixel[3] == 255) {
        let opaque = image::DynamicImage::ImageRgba8(picture.clone()).into_rgb8();
        bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&opaque)?;
    }
    Ok((bytes.len() <= MOST_BYTES).then_some(bytes))
}

fn decode(bytes: &[u8]) -> Result<RgbaImage> {
    let format = image::guess_format(bytes)?;
    ensure!(
        matches!(format, ImageFormat::WebP | ImageFormat::Jpeg),
        "Unknown stored preview"
    );
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(400), Some(240));
    reader.limits(limits);
    Ok(reader.decode()?.into_rgba8())
}

fn store(
    connection: &mut Connection,
    path: &Path,
    stamp: (i64, i64),
    bytes: &[u8],
    length: Option<Duration>,
) -> Result<()> {
    let length = length.and_then(|length| i64::try_from(length.as_millis()).ok());
    let transaction = connection.transaction()?;
    // Nothing is stored for an entry that left in the meantime.
    transaction.execute(
        "INSERT OR REPLACE INTO capture_thumbnails(capture_id,file_size,modified,length_ms,picture)
         SELECT id,?2,?3,?4,?5 FROM captures WHERE file_path=?1",
        params![
            path.to_str().context("Invalid image path")?,
            stamp.0,
            stamp.1,
            length,
            bytes
        ],
    )?;
    transaction.execute(
        "DELETE FROM capture_thumbnails WHERE capture_id<=(
             SELECT capture_id FROM capture_thumbnails ORDER BY capture_id DESC LIMIT 1 OFFSET ?1)",
        [MOST],
    )?;
    Ok(transaction.commit()?)
}

type StoredPicture = (Vec<u8>, Option<i64>);

fn read(
    connection: &Connection,
    entry: &HistoryEntry,
    stamp: (i64, i64),
) -> Result<Option<StoredPicture>> {
    Ok(connection
        .query_row(
            "SELECT picture,length_ms FROM capture_thumbnails
             WHERE capture_id=?1 AND file_size=?2 AND modified=?3",
            params![entry.id, stamp.0, stamp.1],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

fn stored(
    library: &HistoryLibrary,
    entry: &HistoryEntry,
    stamp: (i64, i64),
) -> Result<Option<HistoryPicture>> {
    let row = library.with(|connection| read(connection, entry, stamp))?;
    row.map(|(bytes, length)| {
        let length = length.and_then(|length| u64::try_from(length).ok());
        Ok((decode(&bytes)?, length.map(Duration::from_millis)))
    })
    .transpose()
}

/// Tiny stored pictures for files known only by name, in the same order. Nothing when the library
/// does not know the name, or knows several files with it. Never reads the files themselves.
pub fn load_pictures_by_name(
    database: &Path,
    names: &[String],
    cancelled: impl Fn() -> bool,
) -> Result<Vec<Option<RgbaImage>>> {
    let connection = super::open_existing(database)?;
    // None after a second file with the same name.
    let mut found: std::collections::HashMap<&str, Option<i64>> = Default::default();
    let mut captures = connection.prepare("SELECT id,file_path FROM captures")?;
    let mut rows = captures.query([])?;
    while let Some(row) = rows.next()? {
        ensure!(!cancelled(), "Preview request canceled");
        let path = row.get_ref(1)?.as_str()?;
        let name = Path::new(path).file_name().and_then(|name| name.to_str());
        if let Some(name) = names.iter().find(|wanted| Some(wanted.as_str()) == name) {
            let id = row.get(0)?;
            found.entry(name).and_modify(|other| *other = None).or_insert(Some(id));
        }
    }
    let mut picture =
        connection.prepare("SELECT picture FROM capture_thumbnails WHERE capture_id=?1")?;
    names
        .iter()
        .map(|name| {
            ensure!(!cancelled(), "Preview request canceled");
            let Some(id) = found.get(name.as_str()).copied().flatten() else {
                return Ok(None);
            };
            let bytes: Option<Vec<u8>> = picture.query_row([id], |row| row.get(0)).optional()?;
            Ok(bytes.and_then(|bytes| decode(&bytes).ok()).map(|picture| {
                let (width, height) = picture.dimensions();
                let scale = (128. / width as f32).min(88. / height as f32).min(1.);
                let edge = |edge: u32| ((edge as f32 * scale).round() as u32).max(1);
                image::imageops::thumbnail(&picture, edge(width), edge(height))
            }))
        })
        .collect()
}

/// Keeps the small picture of an image that was just saved, from the pixels still in memory.
pub fn record_capture_thumbnail(
    library: &HistoryLibrary,
    path: &Path,
    pixels: &RgbaImage,
) -> Result<()> {
    let stamp = stamp(path)?;
    let picture = crate::history_thumbnail::history_thumbnail_rgba(pixels, || false)?;
    let Some(bytes) = encode(&picture)? else {
        return Ok(());
    };
    library.with(|connection| store(connection, path, stamp, &bytes, None))
}

/// Runs on a worker. Reads the file only when no picture of its current content is stored.
pub fn load_history_picture(
    library: Option<&HistoryLibrary>,
    entry: &HistoryEntry,
    cancelled: impl Fn() -> bool,
) -> Result<HistoryPicture> {
    let known = match library {
        Some(library) => Some((library, stamp(&entry.path)?)),
        None => None,
    };
    if let Some((library, stamp)) = known {
        match stored(library, entry, stamp) {
            Ok(Some(picture)) => return Ok(picture),
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, "a stored preview could not be read"),
        }
    }
    let (picture, length) = if entry.is_recording() {
        let (picture, length) =
            crate::load_recording_preview(&entry.path, entry.width, entry.height, &cancelled)?;
        (picture, Some(length))
    } else {
        (crate::load_image_thumbnail(&entry.path, &cancelled)?, None)
    };
    if let Some((library, stamp)) = known
        && let Err(error) = encode(&picture).and_then(|bytes| match bytes {
            Some(bytes) => library
                .with(|connection| store(connection, &entry.path, stamp, &bytes, length)),
            None => Ok(()),
        })
    {
        // Only the next view takes longer.
        tracing::warn!(%error, "a preview could not be stored");
    }
    Ok((picture, length))
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    fn lookup_newest(database: &Path) -> Result<i64> {
        Ok(capture_history_page(database, None)?.first().context("an entry")?.id)
    }

    #[test]
    fn pictures_are_reused_checked_and_leave_with_their_entry() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("shotlet-thumbnails-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root)?;
        let database = root.join("history.sqlite3");
        let path = root.join("a.png");
        let pixels = RgbaImage::from_pixel(800, 480, image::Rgba([10, 20, 30, 255]));
        pixels.save(&path)?;
        record_saved_capture(&database, &path)?;
        record_capture_thumbnail(&HistoryLibrary::new(database.clone()), &path, &pixels)?;
        let find = || -> Result<HistoryEntry> {
            search_capture_history(&database, None, HistoryFilter::All, "", Default::default())?
                .pop()
                .context("the entry")
        };
        let count = || -> Result<i64> {
            Ok(open_existing(&database)?.query_row(
                "SELECT count(*) FROM capture_thumbnails",
                [],
                |row| row.get(0),
            )?)
        };
        let entry = find()?;
        let library = HistoryLibrary::new(database.clone());
        let kept = stored(&library, &entry, stamp(&path)?)?.context("stored while saving")?;
        assert_eq!(kept.0.dimensions(), (400, 240));
        assert_eq!(kept.0.get_pixel(9, 9).0, [10, 20, 30, 255]);
        let names = ["a.png", "other.png"].map(str::to_owned);
        let pictures = load_pictures_by_name(&database, &names, || false)?;
        assert_eq!(pictures[0].as_ref().context("known by name")?.dimensions(), (128, 77));
        assert!(pictures[1].is_none());
        let folder = root.join("b");
        std::fs::create_dir_all(&folder)?;
        pixels.save(folder.join("a.png"))?;
        record_saved_capture(&database, &folder.join("a.png"))?;
        assert!(load_pictures_by_name(&database, &names, || false)?[0].is_none(), "not sure which");
        remove_history_entry(&database, lookup_newest(&database)?)?;

        // Changed outside the app.
        RgbaImage::from_pixel(80, 48, image::Rgba([200, 0, 0, 255])).save(&path)?;
        let (picture, length) = load_history_picture(Some(&library), &entry, || false)?;
        assert_eq!(picture.get_pixel(1, 1).0, [200, 0, 0, 255]);
        assert!(length.is_none() && stored(&library, &entry, stamp(&path)?)?.is_some());

        let backup = root.join("backup.sqlite3");
        crate::backup_history_database(&database, &backup, || false)?;
        let copy = Connection::open(&backup)?;
        assert_eq!(
            copy.query_row("SELECT count(*) FROM capture_thumbnails", [], |row| row.get::<_, i64>(0))?,
            0
        );
        drop(copy);
        assert_eq!(count()?, 1);
        remove_history_entry(&database, entry.id)?;
        assert_eq!(count()?, 0);
        let bytes = encode(&picture)?.context("a small picture")?;
        library.with(|connection| store(connection, &path, stamp(&path)?, &bytes, None))?;
        assert_eq!(count()?, 0, "the entry is gone");
        drop(library);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
