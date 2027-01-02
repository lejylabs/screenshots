//! Packs a folder into one private ZIP file, so that it can be uploaded with a single link.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// It needs this much room in the temporary folder.
const MAX_ZIP: u64 = 1024 * 1024 * 1024;
const MAX_FILES: usize = 10_000;
/// Keeps every size within the classic format, also for files that shrink to almost nothing.
const MAX_INPUT: u64 = 1024 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
const PREFIX: &str = "shotlet-folder-";
/// What the system puts into folders by itself.
const CLUTTER: [&str; 3] = ["thumbs.db", "desktop.ini", ".ds_store"];

/// The packed folder. Its file is deleted when this goes away.
pub struct FolderZip {
    folder: PathBuf,
    path: PathBuf,
}

impl FolderZip {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for FolderZip {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.folder) {
            tracing::warn!(%error, "a packed folder could not be deleted");
        }
    }
}

/// Links are not followed, because they can lead out of the folder.
pub fn zip_folder(source: &Path, cancelled: impl Fn() -> bool) -> Result<FolderZip> {
    zip_folder_in(&std::env::temp_dir(), source, MAX_ZIP, &cancelled)
}

fn zip_folder_in(
    temporary: &Path,
    source: &Path,
    limit: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<FolderZip> {
    remove_leftovers(temporary);
    let files = list_files(source, cancelled)?;
    let name = source
        .file_name()
        .map_or_else(|| "Folder".into(), |name| name.to_string_lossy().into_owned());
    let folder = temporary.join(format!("{PREFIX}{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder).context("Could not create a temporary folder")?;
    let made = FolderZip { path: folder.join(format!("{name}.zip")), folder };
    let output = File::create_new(&made.path).context("Could not create the ZIP file")?;
    write_zip(output, &files, limit, cancelled)?;
    Ok(made)
}

/// Those of a program that ended in the middle of an upload.
fn remove_leftovers(temporary: &Path) {
    let Ok(entries) = std::fs::read_dir(temporary) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry.file_name().to_str().is_some_and(|name| {
            name.strip_prefix(PREFIX).is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
        }) && entry.metadata().is_ok_and(|data| {
            data.is_dir()
                && data
                    .modified()
                    .ok()
                    .and_then(|at| SystemTime::now().duration_since(at).ok())
                    .is_some_and(|age| age > Duration::from_secs(24 * 60 * 60))
        });
        if old {
            std::fs::remove_dir_all(entry.path()).ok();
        }
    }
}

struct Source {
    path: PathBuf,
    /// Inside the ZIP, with `/` between the folders.
    name: Box<str>,
}

fn list_files(source: &Path, cancelled: &dyn Fn() -> bool) -> Result<Vec<Source>> {
    ensure!(source.is_dir(), "This is not a folder");
    let mut files = Vec::new();
    let mut total = 0_u64;
    let mut folders = vec![(source.to_owned(), String::new(), 0)];
    while let Some((folder, prefix, depth)) = folders.pop() {
        ensure!(depth < MAX_DEPTH, "The folder is nested too deeply");
        let entries = std::fs::read_dir(&folder)
            .with_context(|| format!("Could not read the folder {}", folder.display()))?;
        for entry in entries {
            ensure!(!cancelled(), "Canceled");
            let entry = entry?;
            let kind = entry.file_type()?;
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if kind.is_dir() {
                folders.push((entry.path(), format!("{prefix}{name}/"), depth + 1));
                ensure!(folders.len() <= MAX_FILES, "The folder has too many folders");
            } else if kind.is_file() && !CLUTTER.contains(&name.to_lowercase().as_str()) {
                ensure!(files.len() < MAX_FILES, "The folder has more than 10000 files");
                total = total.saturating_add(entry.metadata()?.len());
                ensure!(total <= MAX_INPUT, "The folder has more than 1 GiB");
                files.push(Source {
                    path: entry.path(),
                    name: format!("{prefix}{name}").into_boxed_str(),
                });
            }
        }
    }
    ensure!(!files.is_empty(), "The folder has no files");
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

struct Entry {
    crc: u32,
    packed: u32,
    size: u32,
    offset: u32,
    time: [u16; 2],
}

/// Everything after the signature that the header in front of a file and the one in the list share.
fn shared_header(entry: &Entry, name: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(26);
    // Version 2.0, names are UTF-8, deflate.
    for value in [20, 1 << 11, 8, entry.time[0], entry.time[1]] {
        bytes.extend(u16::to_le_bytes(value));
    }
    for value in [entry.crc, entry.packed, entry.size] {
        bytes.extend(value.to_le_bytes());
    }
    let length = u16::try_from(name.len()).context("A file name is too long")?;
    bytes.extend(length.to_le_bytes());
    bytes.extend([0; 2]);
    Ok(bytes)
}

fn write_zip(
    output: File,
    files: &[Source],
    limit: u64,
    cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let too_large = || format!("The folder is larger than {} MiB as a ZIP", limit / 1024 / 1024);
    let mut output = BufWriter::new(output);
    let mut entries = Vec::with_capacity(files.len());
    let mut position = 0_u64;
    let mut buffer = vec![0; 64 * 1024];
    let mut input_total = 0;
    for file in files {
        let offset = u32::try_from(position)?;
        let mut input = BufReader::new(
            File::open(&file.path)
                .with_context(|| format!("Could not read {}", file.path.display()))?,
        );
        let modified = input.get_ref().metadata()?.modified().ok();
        let mut entry = Entry { crc: 0, packed: 0, size: 0, offset, time: dos_time(modified) };
        let header = 30 + file.name.len() as u64;
        output.write_all(b"PK\x03\x04")?;
        output.write_all(&shared_header(&entry, &file.name)?)?;
        output.write_all(file.name.as_bytes())?;
        let mut hash = crc32fast::Hasher::new();
        let mut packer =
            flate2::write::DeflateEncoder::new(&mut output, flate2::Compression::default());
        let mut size = 0;
        loop {
            ensure!(!cancelled(), "Canceled");
            let read = input
                .read(&mut buffer)
                .with_context(|| format!("Could not read {}", file.path.display()))?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
            packer.write_all(&buffer[..read])?;
            size += read as u64;
            // A file can grow while it is read.
            ensure!(input_total + size <= MAX_INPUT, "The folder has more than 1 GiB");
            if position + header + packer.total_out() > limit {
                bail!(too_large());
            }
        }
        packer.try_finish()?;
        let packed = packer.total_out();
        drop(packer);
        input_total += size;
        entry.crc = hash.finalize();
        entry.packed = u32::try_from(packed)?;
        entry.size = u32::try_from(size)?;
        output.seek(SeekFrom::Start(position + 4))?;
        output.write_all(&shared_header(&entry, &file.name)?)?;
        position += header + packed;
        output.seek(SeekFrom::Start(position))?;
        entries.push(entry);
    }
    let list = position;
    for (entry, file) in entries.iter().zip(files) {
        output.write_all(b"PK\x01\x02\x14\x00")?;
        output.write_all(&shared_header(entry, &file.name)?)?;
        // No comment, first disk, no attributes.
        output.write_all(&[0; 10])?;
        output.write_all(&entry.offset.to_le_bytes())?;
        output.write_all(file.name.as_bytes())?;
        position += 46 + file.name.len() as u64;
    }
    let count = u16::try_from(entries.len())?.to_le_bytes();
    output.write_all(b"PK\x05\x06\0\0\0\0")?;
    output.write_all(&count)?;
    output.write_all(&count)?;
    output.write_all(&u32::try_from(position - list)?.to_le_bytes())?;
    output.write_all(&u32::try_from(list)?.to_le_bytes())?;
    output.write_all(&[0; 2])?;
    output.flush()?;
    if position + 22 > limit {
        bail!(too_large());
    }
    Ok(())
}

/// Local time as the format wants it; it cannot store years before 1980.
fn dos_time(at: Option<SystemTime>) -> [u16; 2] {
    let Some(at) = at
        .and_then(|at| jiff::Timestamp::try_from(at).ok())
        .map(crate::filenames::local)
        .filter(|at| (1980..=2107).contains(&at.year()))
    else {
        return [0, (1 << 5) | 1];
    };
    [
        ((at.hour() as u16) << 11) | ((at.minute() as u16) << 5) | (at.second() as u16 / 2),
        ((at.year() - 1980) as u16) << 9 | ((at.month() as u16) << 5) | at.day() as u16,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(bytes: &[u8], at: usize, length: usize) -> usize {
        bytes[at..at + length].iter().rev().fold(0, |all, byte| all << 8 | usize::from(*byte))
    }

    /// Reads by the list at the end, like other programs do.
    fn unzip(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let end = bytes.len() - 22;
        assert_eq!(&bytes[end..end + 4], b"PK\x05\x06");
        let mut at = number(bytes, end + 16, 4);
        assert_eq!(at + number(bytes, end + 12, 4), end);
        (0..number(bytes, end + 10, 2))
            .map(|_| {
                assert_eq!(&bytes[at..at + 4], b"PK\x01\x02");
                let length = number(bytes, at + 28, 2);
                let name = &bytes[at + 46..at + 46 + length];
                let start = number(bytes, at + 42, 4);
                assert_eq!(&bytes[start..start + 4], b"PK\x03\x04");
                assert_eq!(bytes[start + 4..start + 30], bytes[at + 6..at + 32]);
                assert_eq!(&bytes[start + 30..start + 30 + length], name);
                let packed = number(bytes, at + 20, 4);
                let data = &bytes[start + 30 + length..][..packed];
                let mut content = Vec::new();
                flate2::read::DeflateDecoder::new(data).read_to_end(&mut content).unwrap();
                assert_eq!(content.len(), number(bytes, at + 24, 4));
                assert_eq!(crc32fast::hash(&content) as usize, number(bytes, at + 16, 4));
                at += 46 + length;
                (String::from_utf8(name.to_vec()).unwrap(), content)
            })
            .collect()
    }

    #[test]
    fn a_folder_becomes_one_zip_and_leaves_nothing_behind() {
        let root = std::env::temp_dir().join(format!("shotlet-zip-{}", uuid::Uuid::new_v4()));
        let source = root.join("Müll & more");
        std::fs::create_dir_all(source.join("inner/deep")).unwrap();
        std::fs::create_dir_all(source.join("empty")).unwrap();
        // Nothing that deflate could make smaller.
        let mut state = 1_u32;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state as u8
        })
        .take(200_000)
        .collect();
        std::fs::write(source.join("inner/deep/größe.bin"), &noise).unwrap();
        std::fs::write(source.join("a.txt"), "hello").unwrap();
        std::fs::write(source.join("nothing"), "").unwrap();
        std::fs::write(source.join("Thumbs.db"), "clutter").unwrap();
        let leftover = root.join(format!("{PREFIX}{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&leftover).unwrap();

        let zip = zip_folder_in(&root, &source, MAX_ZIP, &|| false).unwrap();
        assert_eq!(zip.path().file_name().unwrap(), "Müll & more.zip");
        assert_eq!(
            unzip(&std::fs::read(zip.path()).unwrap()),
            [
                ("a.txt".to_owned(), b"hello".to_vec()),
                ("inner/deep/größe.bin".to_owned(), noise),
                ("nothing".to_owned(), Vec::new()),
            ]
        );
        drop(zip);
        assert!(leftover.is_dir(), "another copy may still upload a recent one");
        std::fs::remove_dir(leftover).unwrap();

        let fails = |source: &Path, limit, canceled: bool| {
            let error = zip_folder_in(&root, source, limit, &|| canceled).err().unwrap();
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1, "nothing is left");
            error.to_string()
        };
        assert!(fails(&source, 50_000, false).contains("larger than"));
        assert_eq!(fails(&source, MAX_ZIP, true), "Canceled");
        assert_eq!(fails(&source.join("empty"), MAX_ZIP, false), "The folder has no files");
        assert_eq!(fails(&source.join("a.txt"), MAX_ZIP, false), "This is not a folder");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn file_times_fit_the_format() {
        assert_eq!(dos_time(None), [0, 33]);
        assert_eq!(dos_time(Some(SystemTime::UNIX_EPOCH)), [0, 33]);
        let date = dos_time(Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)))[1];
        assert_eq!(date >> 9, 2027 - 1980);
    }
}
