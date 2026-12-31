//! File names from patterns, free paths and random IDs.
use anyhow::{Context as _, Result, ensure};
use jiff::civil::DateTime;
use std::path::{Path, PathBuf};

/// Wall-clock time of this computer, asked from the system once per saved picture.
fn local_now() -> DateTime {
    local(jiff::Timestamp::now())
}

/// Wall-clock time here at a stored UTC time, or now; `None` when it is not a timestamp.
pub fn local_time(created_at: Option<&str>) -> Option<DateTime> {
    Some(match created_at {
        Some(created_at) => local(created_at.parse().ok()?),
        None => local_now(),
    })
}

pub(crate) fn local(at: jiff::Timestamp) -> DateTime {
    let utc = jiff::tz::TimeZone::UTC.to_datetime(at);
    system_local_time(at, utc).unwrap_or(utc)
}

#[cfg(target_os = "windows")]
fn system_local_time(_: jiff::Timestamp, utc: DateTime) -> Option<DateTime> {
    use windows_sys::Win32::{
        Foundation::SYSTEMTIME, System::Time::SystemTimeToTzSpecificLocalTime,
    };
    let utc = SYSTEMTIME {
        wYear: u16::try_from(utc.year()).ok()?,
        wMonth: utc.month() as u16,
        wDayOfWeek: 0,
        wDay: utc.day() as u16,
        wHour: utc.hour() as u16,
        wMinute: utc.minute() as u16,
        wSecond: utc.second() as u16,
        wMilliseconds: utc.millisecond() as u16,
    };
    // SAFETY: both structures live on this stack; no time zone means the one in use.
    let local = unsafe {
        let mut local = std::mem::zeroed();
        (SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0).then_some(local)
    }?;
    civil(
        i32::from(local.wYear),
        i32::from(local.wMonth),
        i32::from(local.wDay),
        i32::from(local.wHour),
        i32::from(local.wMinute),
        i32::from(local.wSecond),
        i32::from(local.wMilliseconds) * 1_000_000,
    )
}

#[cfg(unix)]
fn system_local_time(at: jiff::Timestamp, _: DateTime) -> Option<DateTime> {
    let seconds = at.as_second() as libc::time_t;
    // SAFETY: both pointers are valid for the call and the result lives on this stack.
    let local = unsafe {
        let mut local: libc::tm = std::mem::zeroed();
        (!libc::localtime_r(&seconds, &mut local).is_null()).then_some(local)
    }?;
    civil(
        local.tm_year + 1900,
        local.tm_mon + 1,
        local.tm_mday,
        local.tm_hour,
        local.tm_min,
        local.tm_sec,
        at.subsec_nanosecond().max(0),
    )
}

fn civil(
    year: i32,
    month: i32,
    day: i32,
    hour: i32,
    minute: i32,
    second: i32,
    nanos: i32,
) -> Option<DateTime> {
    DateTime::new(
        year as i16,
        month as i8,
        day as i8,
        hour as i8,
        minute as i8,
        second.min(59) as i8,
        nanos,
    )
    .ok()
}

/// Longest template a person can store.
pub const MAX_NAME_TEMPLATE: usize = 160;
const DEFAULT_CAPTURE: &str = "Screenshot {date} {time}";
const DEFAULT_RECORDING: &str = "Recording {date} {time}";
/// Leaves room for ` (2)`, an extension and the names of unfinished files.
const MOST_NAME_BYTES: usize = 200;
const MOST_TITLE_CHARS: usize = 60;
const MOST_FOLDERS: usize = 4;

/// The placeholders with a short explanation, in the order the menu shows them.
pub const NAME_PLACEHOLDERS: [&[(&str, &str)]; 4] = [
    &[
        ("{date}", "Date"),
        ("{time}", "Time"),
        ("{year}", "Year"),
        ("{month}", "Month"),
        ("{day}", "Day"),
        ("{hour}", "Hour"),
        ("{minute}", "Minute"),
        ("{second}", "Second"),
        ("{ms}", "Millisecond"),
    ],
    &[("{app}", "Program"), ("{title}", "Window title")],
    &[("{width}", "Width in pixels"), ("{height}", "Height in pixels")],
    &[
        ("{counter}", "Counter"),
        ("{random}", "Random characters"),
        ("{cuid2}", "Random ID (cuid2)"),
    ],
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Date,
    Time,
    Year,
    Month,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
    App,
    Title,
    Width,
    Height,
    Counter(usize),
    Random(usize),
    Cuid2(usize),
}

impl Field {
    fn parse(text: &str) -> Result<Self> {
        let (name, length) = match text.split_once(':') {
            Some((name, length)) => {
                let length = Some(length)
                    .filter(|length| length.bytes().all(|byte| byte.is_ascii_digit()))
                    .and_then(|length| length.parse::<usize>().ok())
                    .context("Write a length as a number, for example {counter:4}")?;
                (name, Some(length))
            }
            None => (text, None),
        };
        let bounded = |default: usize, range: std::ops::RangeInclusive<usize>| {
            let length = length.unwrap_or(default);
            ensure!(
                range.contains(&length),
                "{{{name}}} can be {} to {} characters long",
                range.start(),
                range.end()
            );
            Ok(length)
        };
        match name {
            "counter" => return Ok(Self::Counter(bounded(1, 1..=9)?)),
            "random" => return Ok(Self::Random(bounded(8, 1..=32)?)),
            "cuid2" => return Ok(Self::Cuid2(bounded(CUID2_LENGTH, 2..=32)?)),
            _ => {}
        }
        let field = match name {
            "date" => Self::Date,
            "time" => Self::Time,
            "year" => Self::Year,
            "month" => Self::Month,
            "day" => Self::Day,
            "hour" => Self::Hour,
            "minute" => Self::Minute,
            "second" => Self::Second,
            "ms" => Self::Millisecond,
            "app" => Self::App,
            "title" => Self::Title,
            "width" => Self::Width,
            "height" => Self::Height,
            _ => anyhow::bail!("Unknown placeholder {{{text}}}"),
        };
        ensure!(length.is_none(), "{{{name}}} has no length");
        Ok(field)
    }
}

enum Piece<'a> {
    Text(&'a str),
    Field(Field),
}

/// What no system can store in a name, and what would make a shown name misleading.
fn unusable(c: char) -> bool {
    c.is_control()
        || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

fn pieces(template: &str) -> Result<Vec<Piece<'_>>> {
    let mut pieces = Vec::new();
    let mut rest = template;
    while !rest.is_empty() {
        let end = rest.find(['{', '}']).unwrap_or(rest.len());
        let (text, after) = rest.split_at(end);
        ensure!(
            !text.chars().any(unusable),
            "These characters cannot be used in a name: < > : \" / \\ | ? *"
        );
        if !text.is_empty() {
            pieces.push(Piece::Text(text));
        }
        rest = after;
        if !rest.is_empty() {
            let (field, after) = rest
                .strip_prefix('{')
                .and_then(|inside| inside.split_once('}'))
                .context("Placeholders are written as {date}")?;
            pieces.push(Piece::Field(Field::parse(field)?));
            rest = after;
        }
    }
    Ok(pieces)
}

fn fields(template: &str) -> Vec<Field> {
    pieces(template)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Field(field) => Some(field),
            Piece::Text(_) => None,
        })
        .collect()
}

pub fn validate_capture_name_template(template: &str) -> Result<()> {
    ensure!(
        template.len() <= MAX_NAME_TEMPLATE,
        "A name pattern can have at most {MAX_NAME_TEMPLATE} characters"
    );
    pieces(template)?;
    let end = template.trim_end().to_ascii_lowercase();
    ensure!(
        ![".png", ".jpg", ".jpeg", ".webp", ".gif", ".mp4"].iter().any(|kind| end.ends_with(kind)),
        "Leave out the file extension; it follows the chosen format"
    );
    Ok(())
}

/// Folders below the save folder, separated by `/`.
pub fn validate_capture_folder_template(template: &str) -> Result<()> {
    ensure!(
        template.len() <= MAX_NAME_TEMPLATE,
        "A name pattern can have at most {MAX_NAME_TEMPLATE} characters"
    );
    if template.trim().is_empty() {
        return Ok(());
    }
    let folders: Vec<_> = template.trim().split(['/', '\\']).collect();
    ensure!(folders.len() <= MOST_FOLDERS, "Use at most {MOST_FOLDERS} folders inside each other");
    for folder in folders {
        ensure!(
            !folder.trim_matches([' ', '.']).is_empty(),
            "Write folders like {{year}}/{{month}}, without a / at the start or end"
        );
        pieces(folder)?;
        ensure!(
            !fields(folder)
                .iter()
                .any(|field| matches!(field, Field::Counter(_) | Field::Random(_) | Field::Cuid2(_))),
            "Counter and random characters only work in file names"
        );
    }
    Ok(())
}

/// The patterns of the user; empty ones stand for the default.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureNaming {
    pub name: String,
    /// Used instead of `name` while the program is known.
    pub window_name: String,
    pub folder: String,
}

/// What a name can say about the picture. Unknown texts are empty.
#[derive(Clone, Copy, Debug, Default)]
pub struct NameDetails<'a> {
    pub app: &'a str,
    pub title: &'a str,
    pub width: u32,
    pub height: u32,
    pub recording: bool,
}

impl CaptureNaming {
    /// Whether the window has to be known before the file gets its name.
    pub fn needs_window(&self) -> bool {
        !self.window_name.trim().is_empty()
            || [&self.name, &self.folder].into_iter().any(|template| {
                fields(template).iter().any(|field| matches!(field, Field::App | Field::Title))
            })
    }

    pub fn counts(&self) -> bool {
        [&self.name, &self.window_name].into_iter().any(|template| {
            fields(template).iter().any(|field| matches!(field, Field::Counter(_)))
        })
    }

    fn template(&self, details: NameDetails<'_>) -> &str {
        let known = !details.app.trim().is_empty();
        let chosen = Some(self.window_name.trim())
            .filter(|template| known && !template.is_empty())
            .unwrap_or(self.name.trim());
        match (chosen.is_empty(), details.recording) {
            (false, _) => chosen,
            (true, false) => DEFAULT_CAPTURE,
            (true, true) => DEFAULT_RECORDING,
        }
    }

    /// A free path below `base`. Call on a worker, right before the file is written.
    pub fn path(
        &self,
        base: &Path,
        details: NameDetails<'_>,
        extension: &str,
        database: Option<&Path>,
    ) -> Result<PathBuf> {
        let time = local_now();
        let template = self.template(details);
        let folder = folder_at(&self.folder, details, time)?;
        let number = if fields(template).iter().any(|field| matches!(field, Field::Counter(_))) {
            // A counter that cannot be kept must not cost the picture; `(2)` keeps names apart.
            database.map_or(1, |database| {
                next_capture_number(database).unwrap_or_else(|error| {
                    tracing::warn!(%error, "the counter for file names was not stored");
                    1
                })
            })
        } else {
            0
        };
        let stem = stem_at(template, details, time, number, false)?;
        free_library_path(&base.join(folder), stem, extension, database)
    }

    /// A free path for an image made from another one, which gives it its name.
    pub fn path_for_copy(
        &self,
        base: &Path,
        name: &str,
        details: NameDetails<'_>,
        extension: &str,
        database: Option<&Path>,
    ) -> Result<PathBuf> {
        let folder = folder_at(&self.folder, details, local_now())?;
        free_library_path(&base.join(folder), name.to_owned(), extension, database)
    }

    /// The same without a counter that moves on or real random characters, for the settings.
    pub fn example(&self, details: NameDetails<'_>, number: u64, extension: &str) -> Result<String> {
        validate_capture_name_template(&self.name)?;
        validate_capture_name_template(&self.window_name)?;
        validate_capture_folder_template(&self.folder)?;
        let time = local_now();
        let name = stem_at(self.template(details), details, time, number, true)?;
        let folder = folder_at(&self.folder, details, time)?;
        let path = folder.join(format!("{name}.{extension}"));
        Ok(path.to_string_lossy().into_owned())
    }

    /// A name for pixels that were never saved. The counter only counts files, so it is left out.
    pub fn stem(&self, details: NameDetails<'_>) -> Result<String> {
        stem_at(self.template(details), details, local_now(), 0, false)
    }
}

fn free_library_path(
    folder: &Path,
    mut stem: String,
    extension: &str,
    database: Option<&Path>,
) -> Result<PathBuf> {
    if cfg!(target_os = "windows") {
        // Most programs still stop at 260 characters for a whole path.
        let used = folder.as_os_str().to_string_lossy().encode_utf16().count();
        shorten(&mut stem, 235_usize.saturating_sub(used).max(32), char::len_utf16);
    }
    let known = crate::history::known_capture_paths(database)?;
    free_path(folder, &stem, extension, |path| {
        Ok(path.symlink_metadata().is_ok() || known(path)?)
    })
}

/// The path itself, or the next free one if it was taken in the meantime.
// Recordings, its only user, exist on Windows only.
#[cfg(any(target_os = "windows", test))]
pub(crate) fn still_free(path: &Path) -> Result<PathBuf> {
    let part = |part: Option<&std::ffi::OsStr>| {
        part.and_then(std::ffi::OsStr::to_str).map(str::to_owned).context("The file has no name")
    };
    let folder = path.parent().context("The file has no folder")?;
    free_path(folder, &part(path.file_stem())?, &part(path.extension())?, |path| {
        Ok(path.symlink_metadata().is_ok())
    })
}

fn folder_at(template: &str, details: NameDetails<'_>, time: DateTime) -> Result<PathBuf> {
    validate_capture_folder_template(template)?;
    template
        .trim()
        .split(['/', '\\'])
        .filter(|folder| !folder.is_empty())
        .map(|folder| fill(folder, details, time, 0, false))
        // A folder named after an unknown program is left out.
        .filter(|folder| folder.as_ref().map_or(true, |folder| !folder.is_empty()))
        .collect()
}

fn stem_at(
    template: &str,
    details: NameDetails<'_>,
    time: DateTime,
    number: u64,
    example: bool,
) -> Result<String> {
    validate_capture_name_template(template)?;
    let stem = fill(template, details, time, number, example)?;
    if stem.is_empty() {
        let default = if details.recording { DEFAULT_RECORDING } else { DEFAULT_CAPTURE };
        return fill(default, details, time, number, example);
    }
    Ok(stem)
}

/// One name of a file or folder that every supported system can store; empty if nothing is left.
fn fill(
    template: &str,
    details: NameDetails<'_>,
    time: DateTime,
    number: u64,
    example: bool,
) -> Result<String> {
    use std::fmt::Write as _;
    let mut name = String::new();
    let mut unknown = false;
    for piece in pieces(template)? {
        let field = match piece {
            Piece::Text(text) => {
                name.push_str(text);
                continue;
            }
            Piece::Field(field) => field,
        };
        let mut push_time = |format: &str| write!(name, "{}", time.strftime(format));
        match field {
            Field::Date => push_time("%Y-%m-%d")?,
            Field::Time => push_time("%H-%M-%S")?,
            Field::Year => push_time("%Y")?,
            Field::Month => push_time("%m")?,
            Field::Day => push_time("%d")?,
            Field::Hour => push_time("%H")?,
            Field::Minute => push_time("%M")?,
            Field::Second => push_time("%S")?,
            Field::Millisecond => push_time("%3f")?,
            Field::Width | Field::Height => {
                let pixels = if field == Field::Width { details.width } else { details.height };
                write!(name, "{pixels}")?;
            }
            Field::App | Field::Title => {
                let text = if field == Field::App { app_name(details.app) } else { details.title };
                let text: String = text
                    .trim()
                    .chars()
                    .take(MOST_TITLE_CHARS)
                    .map(|c| if unusable(c) { '_' } else { c })
                    .collect();
                unknown |= text.is_empty();
                name.push_str(text.trim());
            }
            // A counter starts at 1.
            Field::Counter(_) if number == 0 => unknown = true,
            Field::Counter(digits) => write!(name, "{number:0digits$}")?,
            Field::Random(length) if example => name.extend("k7m2x9pa".chars().cycle().take(length)),
            Field::Cuid2(length) if example => {
                name.extend("tz4a98xxat96iws9zmbrgj3a".chars().cycle().take(length))
            }
            Field::Random(length) => name.push_str(&random_characters(length)?),
            Field::Cuid2(length) => name.push_str(&cuid2(length)),
        }
    }
    if unknown {
        // The separators around a missing text would stand there twice.
        name = name.replace("()", "").replace("[]", "");
        let mut last = None;
        name.retain(|c| {
            let separator = matches!(c, ' ' | '-' | '_');
            let repeated = separator && last.is_some_and(|last| matches!(last, ' ' | '-' | '_'));
            last = Some(c);
            !repeated
        });
        name = name.trim_matches([' ', '-', '_']).to_owned();
    }
    shorten(&mut name, MOST_NAME_BYTES, char::len_utf8);
    // A leading dot hides files on Unix; Windows drops dots and spaces at the end.
    name = name.trim_start_matches([' ', '.']).trim_end_matches([' ', '.']).to_owned();
    if is_device_name(&name) {
        name.insert(0, '_');
    }
    Ok(name)
}

fn app_name(app: &str) -> &str {
    let app = app.trim();
    match app.len().checked_sub(4).and_then(|at| app.split_at_checked(at)) {
        Some((name, end)) if end.eq_ignore_ascii_case(".exe") => name,
        _ => app,
    }
}

fn shorten(name: &mut String, most: usize, size: fn(char) -> usize) {
    let mut used = 0;
    if let Some((end, _)) = name.char_indices().find(|(_, c)| {
        used += size(*c);
        used > most
    }) {
        name.truncate(end);
        name.truncate(name.trim_end_matches([' ', '.']).len());
    }
}

/// Windows opens a device instead of a file for these, with any extension.
fn is_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"))
            .is_some_and(|port| {
                let mut port = port.chars();
                matches!(port.next(), Some('0'..='9' | '¹' | '²' | '³')) && port.next().is_none()
            })
}

/// `name.png`, then `name (2).png` and so on. Never proposes a path that is taken.
fn free_path(
    folder: &Path,
    stem: &str,
    extension: &str,
    taken: impl Fn(&Path) -> Result<bool>,
) -> Result<PathBuf> {
    let path = |number: u64| {
        folder.join(match number {
            1 => format!("{stem}.{extension}"),
            _ => format!("{stem} ({number}).{extension}"),
        })
    };
    let mut free = 1;
    while free <= 16 {
        if !taken(&path(free))? {
            return Ok(path(free));
        }
        free += 1;
    }
    // A fixed name in a full folder: look ahead in growing steps, then close in on the gap.
    let mut used = free - 1;
    while taken(&path(free))? {
        ensure!(free < 1 << 40, "No free file name was found");
        used = free;
        free *= 2;
    }
    while free - used > 1 {
        let middle = used + (free - used) / 2;
        if taken(&path(middle))? {
            used = middle;
        } else {
            free = middle;
        }
    }
    Ok(path(free))
}

/// Easy to read aloud: no `0`, `1`, `l` or `o`.
fn random_characters(length: usize) -> Result<String> {
    const CHARACTERS: &[u8; 32] = b"abcdefghijkmnpqrstuvwxyz23456789";
    let mut bytes = [0_u8; 32];
    let bytes = bytes.get_mut(..length).context("Too many random characters")?;
    fill_random(bytes);
    Ok(bytes.iter().map(|byte| char::from(CHARACTERS[usize::from(byte & 31)])).collect())
}

fn fill_random(bytes: &mut [u8]) {
    getrandom::fill(bytes).expect("operating system random source");
}

const CUID2_LENGTH: usize = 24;

/// A random ID after the cuid2 scheme: a letter, then base 36 out of a SHA-3 hash of time, counter
/// and random bytes. Nobody can guess it or read the time from it, so it does not sort by time.
pub fn cuid2(length: usize) -> String {
    static COUNT: std::sync::OnceLock<std::sync::atomic::AtomicU64> = std::sync::OnceLock::new();
    let length = length.clamp(2, 32);
    let mut random = [0_u8; 64];
    fill_random(&mut random);
    let count = COUNT
        .get_or_init(|| {
            let mut start = [0; 4];
            fill_random(&mut start);
            u64::from(u32::from_le_bytes(start)).into()
        })
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut hash = aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA3_512);
    hash.update(&jiff::Timestamp::now().as_millisecond().to_le_bytes());
    hash.update(&count.to_le_bytes());
    hash.update(&std::process::id().to_le_bytes());
    hash.update(&random);
    let mut number: [u8; 64] = hash.finish().as_ref().try_into().expect("512 bits");
    let mut letter = [0_u8; 1];
    loop {
        fill_random(&mut letter);
        // 234 is 9 × 26, so every letter is equally likely.
        if letter[0] < 234 {
            break;
        }
    }
    let mut id = String::with_capacity(length);
    id.push(char::from(b'a' + letter[0] % 26));
    while id.len() < length {
        // The remainder of the whole number, as in writing it down in base 36.
        let digit = number.iter_mut().fold(0_u32, |rest, byte| {
            let value = rest << 8 | u32::from(*byte);
            *byte = (value / 36) as u8;
            value % 36
        });
        id.push(char::from_digit(digit, 36).expect("below 36"));
    }
    id
}

/// Its own small file next to the library, so no other change of the settings can turn it back.
fn number_file(database: &Path) -> PathBuf {
    database.with_file_name("name-counter.txt")
}

static NUMBER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The number the next file with `{counter}` gets.
pub fn capture_number(database: &Path) -> Result<u64> {
    match std::fs::read_to_string(number_file(database)) {
        Ok(text) => Ok(text.trim().parse().unwrap_or(1).max(1)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(1),
        Err(error) => Err(error.into()),
    }
}

fn next_capture_number(database: &Path) -> Result<u64> {
    let _one = NUMBER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let number = capture_number(database)?;
    store_number(database, number.saturating_add(1))?;
    Ok(number)
}

pub fn restart_capture_number(database: &Path) -> Result<()> {
    let _one = NUMBER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    store_number(database, 1)
}

fn store_number(database: &Path, number: u64) -> Result<()> {
    let path = number_file(database);
    let part = path.with_extension("part");
    std::fs::write(&part, number.to_string())?;
    std::fs::rename(&part, &path)?;
    Ok(())
}

/// A name in a form every server and link keeps as it is.
pub fn web_file_name(name: &str) -> String {
    let name: String = name
        .chars()
        .take(120)
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '_' })
        .collect();
    let name = name.trim_matches(['.', '_']);
    if name.is_empty() { "file".into() } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_times_are_shown_in_the_time_of_this_computer() {
        let shown = local_time(Some("2026-07-01T12:30:15Z")).unwrap();
        let utc = jiff::civil::date(2026, 7, 1).at(12, 30, 15, 0);
        let minutes = (shown.duration_since(utc).as_secs() / 60).abs();
        assert!(minutes <= 14 * 60 && minutes % 15 == 0, "{shown}");
        assert!(local_time(Some("fixture")).is_none());
        assert!(local_time(None).is_some());
    }

    fn noon() -> DateTime {
        jiff::civil::date(2026, 11, 12).at(18, 4, 5, 123_000_000)
    }

    const PAGE: NameDetails<'static> = NameDetails {
        app: "Firefox.exe",
        title: "a/b: \u{202E}gpj.exe | News?",
        width: 1920,
        height: 1080,
        recording: false,
    };

    fn name(template: &str, details: NameDetails<'_>) -> String {
        stem_at(template, details, noon(), 7, false).unwrap()
    }

    #[test]
    fn placeholders_become_names_that_every_system_can_store() {
        assert_eq!(name("Shot-{date}_{time}", PAGE), "Shot-2026-11-12_18-04-05");
        assert_eq!(
            name("{year}.{month}.{day} {hour}{minute}{second}{ms}", PAGE),
            "2026.11.12 180405123"
        );
        assert_eq!(name("{app} {width}x{height} #{counter:4}", PAGE), "Firefox 1920x1080 #0007");
        assert_eq!(name("{title}", PAGE), "a_b_ _gpj.exe _ News_");
        // Nothing known about the window: no doubled or dangling separators.
        assert_eq!(name("{app} - {date} ({title})", NameDetails::default()), "2026-11-12");
        assert_eq!(name("Shot_{app}_{date}", NameDetails::default()), "Shot_2026-11-12");
        assert_eq!(name("{app}", NameDetails::default()), "Screenshot 2026-11-12 18-04-05");
        let title = NameDetails { title: "CON", ..Default::default() };
        assert_eq!(name("{title}", title), "_CON");
        assert_eq!(name("lpt1.x", title), "_lpt1.x");
        assert_eq!(name("Console", title), "Console");
        assert_eq!(name(" ..Shot. ", title), "Shot");
        let long = NameDetails { title: &"ü".repeat(300), ..Default::default() };
        assert_eq!(name("{title}", long).chars().count(), MOST_TITLE_CHARS);
        assert!(name(&"{title}".repeat(5), long).len() <= MOST_NAME_BYTES);
    }

    #[test]
    fn templates_that_leave_the_folder_or_mean_nothing_are_refused() {
        for template in ["", "Screenshot", "Büro_{date}", "v1.2 (neu)", "{random:12}", "{cuid2:32}"] {
            validate_capture_name_template(template).unwrap();
        }
        for template in [
            "../Shot", "a/b", "a\\b", "C:shot", "shot.png", "{unknown}", "{date", "date}", "{}",
            "bad\nname", "a*", "{date:3}", "{counter:0}", "{counter:10}", "{counter:+3}", "{cuid2:1}",
            "{random:33}", &"x".repeat(MAX_NAME_TEMPLATE + 1),
        ] {
            assert!(validate_capture_name_template(template).is_err(), "{template:?}");
        }
        for template in ["", "{year}/{month}", "{app}\\{year}", "Bilder"] {
            validate_capture_folder_template(template).unwrap();
        }
        for template in ["..", "a/../b", "/a", "a/", "a//b", "C:/a", "{counter}", "{cuid2}", "a/b/c/d/e"] {
            assert!(validate_capture_folder_template(template).is_err(), "{template:?}");
        }
        // The text of another program never becomes a folder of its own.
        let folder = |details| folder_at("{title}/{year}", details, noon()).unwrap();
        let climbs = NameDetails { title: "..", ..Default::default() };
        assert_eq!(folder(climbs), Path::new("2026"));
        let nested = NameDetails { title: "../a", ..Default::default() };
        assert_eq!(folder(nested), Path::new("_a").join("2026"));
        assert_eq!(folder(NameDetails::default()), Path::new("2026"));
    }

    #[test]
    fn taken_names_get_the_next_number() -> Result<()> {
        let find = |last: u64| {
            free_path(Path::new("x"), "a.b", "png", |path| {
                let name = path.file_name().unwrap().to_str().unwrap();
                let number = name
                    .strip_prefix("a.b (")
                    .and_then(|name| name.strip_suffix(").png"))
                    .map_or(1, |number| number.parse().unwrap());
                Ok(number <= last)
            })
            .map(|path| path.file_name().unwrap().to_str().unwrap().to_owned())
        };
        assert_eq!(find(0)?, "a.b.png");
        assert_eq!(find(1)?, "a.b (2).png");
        assert_eq!(find(16)?, "a.b (17).png");
        assert_eq!(find(12_345)?, "a.b (12346).png");
        Ok(())
    }

    #[test]
    fn files_get_free_names_a_counter_and_the_window_pattern() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shotlet-names-{}", cuid2(24)));
        std::fs::create_dir(&root)?;
        let database = root.join("history.sqlite3");
        let naming = CaptureNaming {
            name: "Shot {counter:3}".into(),
            window_name: "{app}".into(),
            folder: "{app}".into(),
        };
        assert!(naming.needs_window() && naming.counts());
        let path = |details| naming.path(&root, details, "png", Some(&database));
        assert_eq!(path(NameDetails::default())?, root.join("Shot 001.png"));
        assert_eq!(path(NameDetails::default())?, root.join("Shot 002.png"));
        assert_eq!(capture_number(&database)?, 3);
        restart_capture_number(&database)?;
        assert_eq!(capture_number(&database)?, 1);
        let first = path(PAGE)?;
        assert_eq!(first, root.join("Firefox").join("Firefox.png"));
        std::fs::create_dir(root.join("Firefox"))?;
        std::fs::write(&first, b"kept")?;
        assert_eq!(path(PAGE)?, root.join("Firefox").join("Firefox (2).png"));
        assert_eq!(capture_number(&database)?, 1, "only names with a counter use it up");
        assert_eq!(naming.stem(NameDetails::default())?, "Shot");
        assert_eq!(still_free(&first)?, root.join("Firefox").join("Firefox (2).png"));
        let recording = NameDetails { recording: true, ..Default::default() };
        let name = CaptureNaming::default().path(&root, recording, "mp4", None)?;
        assert!(name.file_name().unwrap().to_str().unwrap().starts_with("Recording 2"));
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn random_ids_have_the_cuid2_form() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..2000 {
            let id = cuid2(24);
            assert_eq!(id.len(), 24);
            assert!(id.starts_with(|c: char| c.is_ascii_lowercase()));
            assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
            assert!(seen.insert(id));
        }
        // Each place uses the whole alphabet, not only a part of it.
        let last: std::collections::HashSet<_> = seen.iter().filter_map(|id| id.chars().last()).collect();
        assert_eq!(last.len(), 36);
        assert_eq!((cuid2(2).len(), cuid2(32).len()), (2, 32));
        assert_eq!(random_characters(8).unwrap().len(), 8);
    }

    #[test]
    fn names_for_servers_need_no_escaping() {
        assert_eq!(web_file_name("Büro 2026 (2)"), "B_ro_2026__2");
        assert_eq!(web_file_name("../\r\n\""), "file");
    }

    #[test]
    #[ignore = "short optimized filename metadata timing; no files, images or native capture"]
    fn filename_template_cost() -> Result<()> {
        for template in ["", "{app} {date} {time} {cuid2}"] {
            let naming = CaptureNaming { name: template.into(), ..Default::default() };
            let mut samples = Vec::with_capacity(1000);
            for _ in 0..1000 {
                let started = std::time::Instant::now();
                std::hint::black_box(naming.stem(PAGE)?);
                samples.push(started.elapsed());
            }
            samples.sort_unstable();
            eprintln!("Name pattern {template:?}: p95={:?}; 1000 synthetic names", samples[949]);
        }
        Ok(())
    }
}
