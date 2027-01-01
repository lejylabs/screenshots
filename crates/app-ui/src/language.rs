//! Translates texts at the moment they are shown. Everything inside the app stays English, so
//! logs, comparisons and tests do not depend on the language. A text without a translation is
//! shown in English.
use app_core::Language;
use gpui::SharedString;
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        RwLock,
        atomic::{AtomicU8, Ordering},
    },
};

/// `English<tab>Translation`, one per line; `{}` (or `{1}`, `{2}` for reordered parts) stands for a
/// part that changes.
const GERMAN: &str = include_str!("language/de.tsv");
const SPANISH: &str = include_str!("language/es.tsv");
const FRENCH: &str = include_str!("language/fr.tsv");
const PORTUGUESE: &str = include_str!("language/pt.tsv");
const SIMPLIFIED_CHINESE: &str = include_str!("language/zh-Hans.tsv");
const HINDI: &str = include_str!("language/hi.tsv");
const RUSSIAN: &str = include_str!("language/ru.tsv");
const INDONESIAN: &str = include_str!("language/id.tsv");
const BENGALI: &str = include_str!("language/bn.tsv");
const JAPANESE: &str = include_str!("language/ja.tsv");
const KOREAN: &str = include_str!("language/ko.tsv");

fn source(language: Language) -> &'static str {
    match language {
        Language::English | Language::System => "",
        Language::German => GERMAN,
        Language::Spanish => SPANISH,
        Language::French => FRENCH,
        Language::Portuguese => PORTUGUESE,
        Language::SimplifiedChinese => SIMPLIFIED_CHINESE,
        Language::Hindi => HINDI,
        Language::Russian => RUSSIAN,
        Language::Indonesian => INDONESIAN,
        Language::Bengali => BENGALI,
        Language::Japanese => JAPANESE,
        Language::Korean => KOREAN,
    }
}

static SHOWN: Translator = Translator::new();

/// The language that is shown, never `System`.
pub(crate) fn active() -> Language {
    SHOWN.active()
}

struct Pattern {
    /// The fixed texts around the changing parts.
    from: Box<[&'static str]>,
    /// Fixed texts around the translated parts (`to.len() == slots.len() + 1`).
    to: Box<[&'static str]>,
    /// Zero-based index into the matched source parts for each slot in `to`.
    slots: Box<[usize]>,
}

struct Catalog {
    exact: HashMap<&'static str, &'static str>,
    patterns: Box<[Pattern]>,
}

type ParsedTarget = (Box<[&'static str]>, Box<[usize]>);

/// Parses a translated pattern with either sequential `{}` or numbered `{1}`, `{2}`, … placeholders.
fn parse_target(to: &'static str, expected: usize) -> Option<ParsedTarget> {
    let mut literals = Vec::with_capacity(expected + 1);
    let mut slots = Vec::with_capacity(expected);
    let mut cursor = 0;
    let mut saw_numbered = false;
    let mut saw_unnumbered = false;
    let bytes = to.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{'
            && let Some(rel_end) = bytes[i + 1..].iter().position(|&b| b == b'}')
        {
            let end = i + 1 + rel_end;
            let inside = &to[i + 1..end];
            if inside.is_empty() {
                saw_unnumbered = true;
                literals.push(&to[cursor..i]);
                slots.push(slots.len());
                cursor = end + 1;
                i = cursor;
                continue;
            }
            if inside.bytes().all(|b| b.is_ascii_digit()) {
                saw_numbered = true;
                let number: usize = inside.parse().ok()?;
                if number == 0 || number > expected {
                    return None;
                }
                literals.push(&to[cursor..i]);
                slots.push(number - 1);
                cursor = end + 1;
                i = cursor;
                continue;
            }
        }
        i += 1;
    }
    literals.push(&to[cursor..]);
    if (saw_numbered && saw_unnumbered) || slots.len() != expected {
        return None;
    }
    if saw_numbered {
        let mut used = vec![false; expected];
        for &slot in &slots {
            if std::mem::replace(&mut used[slot], true) {
                return None;
            }
        }
    }
    Some((literals.into_boxed_slice(), slots.into_boxed_slice()))
}

impl Catalog {
    fn parse(source: &'static str) -> Self {
        let (patterns, exact): (Vec<_>, Vec<_>) = source
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .partition(|(from, _)| from.contains("{}"));
        let mut patterns: Vec<_> = patterns
            .into_iter()
            .filter_map(|(from, to)| {
                let from: Box<[&'static str]> = from.split("{}").collect();
                let expected = from.len().checked_sub(1)?;
                let (to, slots) = parse_target(to, expected)?;
                Some(Pattern { from, to, slots })
            })
            .collect();
        // The more a pattern says, the better it fits.
        patterns.sort_by_key(|pattern| {
            std::cmp::Reverse(pattern.from.iter().map(|part| part.len()).sum::<usize>())
        });
        Self { exact: exact.into_iter().collect(), patterns: patterns.into_boxed_slice() }
    }
}

/// The chosen language and its texts, which are read when the first one is shown.
struct Translator {
    /// Position in `Language::ALL`. Only changed together with `catalog`, under its lock.
    active: AtomicU8,
    catalog: RwLock<Option<Catalog>>,
}

impl Translator {
    const fn new() -> Self {
        Self { active: AtomicU8::new(Language::English as u8), catalog: RwLock::new(None) }
    }

    fn active(&self) -> Language {
        Language::ALL[usize::from(self.active.load(Ordering::Relaxed))]
    }

    /// Returns whether the language is another one now. The texts of the old one are released.
    fn choose(&self, language: Language) -> bool {
        let mut catalog = self.catalog.write().unwrap_or_else(|error| error.into_inner());
        let changed = self.active.swap(language as u8, Ordering::Relaxed) != language as u8;
        if changed {
            *catalog = None;
        }
        changed
    }

    /// Nothing for English, which needs no catalog.
    fn with_catalog<R>(&self, use_it: impl FnOnce(&Catalog) -> R) -> Option<R> {
        if self.active() == Language::English {
            return None;
        }
        if let Some(catalog) = &*self.catalog.read().unwrap_or_else(|error| error.into_inner()) {
            return Some(use_it(catalog));
        }
        let mut catalog = self.catalog.write().unwrap_or_else(|error| error.into_inner());
        // The language may have changed while this waited for the lock.
        let active = self.active();
        (active != Language::English)
            .then(|| use_it(catalog.get_or_insert_with(|| Catalog::parse(source(active)))))
    }

    fn tr(&self, text: SharedString) -> SharedString {
        let translated = self.with_catalog(|catalog| {
            if let Some(found) = catalog.exact.get(text.as_ref()) {
                return Some(SharedString::new_static(found));
            }
            match catalog.find(&text, 0) {
                Some(Cow::Owned(translated)) => Some(translated.into()),
                _ => None,
            }
        });
        translated.flatten().unwrap_or(text)
    }

    fn keywords(&self, words: &[&'static str]) -> Vec<SharedString> {
        self.with_catalog(|catalog| {
            words.iter().filter_map(|word| catalog.exact.get(word)).map(|word| (*word).into()).collect()
        })
        .unwrap_or_default()
    }
}

impl Pattern {
    fn parts<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let (first, rest) = self.from.split_first()?;
        let (last, middle) = rest.split_last()?;
        let mut text = text.strip_prefix(first)?.strip_suffix(last)?;
        let mut parts = Vec::with_capacity(rest.len());
        for fixed in middle {
            let (part, after) = text.split_once(fixed)?;
            parts.push(part);
            text = after;
        }
        parts.push(text);
        Some(parts)
    }
}

impl Catalog {
    fn translate<'a>(&self, text: &'a str, depth: u8) -> Cow<'a, str> {
        self.find(text, depth).unwrap_or(Cow::Borrowed(text))
    }

    /// Nothing for a text that is not known; a text without words is the same in every language.
    fn find<'a>(&self, text: &'a str, depth: u8) -> Option<Cow<'a, str>> {
        if let Some(found) = self.exact.get(text) {
            return Some(Cow::Borrowed(found));
        }
        if !text.contains(|letter: char| letter.is_ascii_alphabetic()) {
            return Some(Cow::Borrowed(text));
        }
        if depth > 3 {
            return None;
        }
        // Several messages in one line. Only when each of them is known: a changing part, such
        // as a file name, may contain the separator too.
        let separator = [" · ", "\n", " | "].into_iter().find(|mark| text.contains(mark));
        if let Some(separator) = separator {
            let parts: Option<Vec<_>> =
                text.split(separator).map(|part| self.find(part, depth + 1)).collect();
            if let Some(parts) = parts {
                return Some(Cow::Owned(parts.join(separator)));
            }
        }
        for pattern in &self.patterns {
            if let Some(parts) = pattern.parts(text) {
                let mut result = pattern.to[0].to_owned();
                for (&slot, fixed) in pattern.slots.iter().zip(&pattern.to[1..]) {
                    result.push_str(&self.translate(parts[slot], depth + 1));
                    result.push_str(fixed);
                }
                return Some(Cow::Owned(result));
            }
        }
        // A name and its value, such as "Proxy: None".
        if let Some((name, value)) = text.split_once(": ")
            && let Some(name) = self.exact.get(name)
        {
            return Some(Cow::Owned(format!("{name}: {}", self.translate(value, depth + 1))));
        }
        let parts: Vec<_> =
            text.split(separator?).map(|part| self.translate(part, depth + 1)).collect();
        Some(Cow::Owned(parts.join(separator?)))
    }
}

/// The text in the language of the user.
pub(crate) fn tr(text: impl Into<SharedString>) -> SharedString {
    SHOWN.tr(text.into())
}

/// Translated words people may search for, in addition to the English ones.
pub(crate) fn keywords(words: &[&'static str]) -> Vec<SharedString> {
    SHOWN.keywords(words)
}

/// A day in the way the language writes it.
pub(crate) fn date(day: shared::timestamp::Date) -> String {
    written_date(active(), day)
}

/// A day together with its weekday, which is given in English.
pub(crate) fn weekday_and_date(weekday: &'static str, day: shared::timestamp::Date) -> String {
    joined_weekday(active(), &tr(weekday), &date(day))
}

fn joined_weekday(language: Language, weekday: &str, date: &str) -> String {
    match language {
        Language::SimplifiedChinese | Language::Japanese | Language::Korean => {
            format!("{date} {weekday}")
        }
        Language::French => format!("{weekday} {date}"),
        _ => format!("{weekday}, {date}"),
    }
}

fn written_date(language: Language, day: shared::timestamp::Date) -> String {
    const MONTHS_EN: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    const MONTHS_ES: [&str; 12] =
        ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    const MONTHS_FR: [&str; 12] =
        ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."];
    const MONTHS_PT: [&str; 12] =
        ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    const MONTHS_HI: [&str; 12] = [
        "जनवरी", "फ़रवरी", "मार्च", "अप्रैल", "मई", "जून",
        "जुलाई", "अगस्त", "सितंबर", "अक्टूबर", "नवंबर", "दिसंबर",
    ];
    const MONTHS_RU: [&str; 12] = [
        "янв.", "февр.", "мар.", "апр.", "мая", "июн.", "июл.", "авг.", "сент.", "окт.", "нояб.", "дек.",
    ];
    const MONTHS_ID: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des"];
    const MONTHS_BN: [&str; 12] = [
        "জানুয়ারি", "ফেব্রুয়ারি", "মার্চ", "এপ্রিল", "মে", "জুন",
        "জুলাই", "আগস্ট", "সেপ্টেম্বর", "অক্টোবর", "নভেম্বর", "ডিসেম্বর",
    ];
    let (year, month, number) = (day.year(), day.month(), day.day());
    let index = usize::from(month.unsigned_abs()) - 1;
    match language {
        Language::English | Language::System => format!("{number} {} {year}", MONTHS_EN[index]),
        Language::German => format!("{number}. {month}. {year}"),
        Language::Spanish => format!("{number} {} {year}", MONTHS_ES[index]),
        Language::French => format!("{number} {} {year}", MONTHS_FR[index]),
        Language::Portuguese => format!("{number} {} {year}", MONTHS_PT[index]),
        Language::SimplifiedChinese | Language::Japanese => format!("{year}年{month}月{number}日"),
        Language::Korean => format!("{year}년 {month}월 {number}일"),
        Language::Hindi => format!("{number} {} {year}", MONTHS_HI[index]),
        Language::Russian => format!("{number} {} {year}", MONTHS_RU[index]),
        Language::Indonesian => format!("{number} {} {year}", MONTHS_ID[index]),
        Language::Bengali => format!("{number} {} {year}", MONTHS_BN[index]),
    }
}

/// Texts for menus of the system.
pub(crate) fn tr_text(text: &str) -> String {
    tr(text.to_owned()).to_string()
}

/// Returns whether shown texts have to be drawn again.
pub(crate) fn choose(language: Language) -> bool {
    SHOWN.choose(match language {
        // Tests must not depend on the computer they run on.
        Language::System if cfg!(test) => Language::English,
        Language::System => app_core::system_language(),
        chosen => chosen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_TRANSLATIONS: [(&str, &str); 11] = [
        ("de.tsv", GERMAN),
        ("es.tsv", SPANISH),
        ("fr.tsv", FRENCH),
        ("pt.tsv", PORTUGUESE),
        ("zh-Hans.tsv", SIMPLIFIED_CHINESE),
        ("hi.tsv", HINDI),
        ("ru.tsv", RUSSIAN),
        ("id.tsv", INDONESIAN),
        ("bn.tsv", BENGALI),
        ("ja.tsv", JAPANESE),
        ("ko.tsv", KOREAN),
    ];

    #[test]
    fn every_line_is_complete_and_keeps_its_changing_parts() {
        for (name, content) in ALL_TRANSLATIONS {
            let mut seen = std::collections::HashSet::new();
            for (index, line) in content.lines().enumerate() {
                let line_number = index + 1;
                let (from, to) = line
                    .split_once('\t')
                    .unwrap_or_else(|| panic!("{name} line {line_number}: missing tab"));
                assert!(
                    !from.is_empty() && !to.trim().is_empty(),
                    "{name} line {line_number}: empty side"
                );
                assert!(
                    seen.insert(from),
                    "{name} line {line_number} is there twice: {from}"
                );
                let expected = from.matches("{}").count();
                assert!(
                    parse_target(to, expected).is_some(),
                    "{name} line {line_number}: invalid placeholders for {from} -> {to}"
                );
                assert!(
                    !from.contains("{}{}"),
                    "{name} line {line_number} is ambiguous"
                );
                // A pattern that begins with anything would also change names and paths.
                assert!(
                    !from.starts_with("{}") || from.len() > 6,
                    "{name} line {line_number} fits too much: {from}"
                );
            }
            assert!(seen.len() > 600, "{name} has too few entries");
        }
    }

    #[test]
    fn every_language_has_exact_same_english_keys_as_german() {
        let german_keys: std::collections::HashSet<&str> =
            GERMAN.lines().filter_map(|line| line.split_once('\t').map(|(k, _)| k)).collect();
        for (name, content) in &ALL_TRANSLATIONS[1..] {
            let keys: std::collections::HashSet<&str> =
                content.lines().filter_map(|line| line.split_once('\t').map(|(k, _)| k)).collect();
            let missing: Vec<_> = german_keys.difference(&keys).copied().collect();
            let extra: Vec<_> = keys.difference(&german_keys).copied().collect();
            assert!(
                missing.is_empty() && extra.is_empty(),
                "{name}: missing keys: {missing:#?}; extra keys: {extra:#?}"
            );
        }
    }

    #[test]
    fn whole_lines_patterns_and_joined_messages_are_translated() {
        let catalog = Catalog::parse(GERMAN);
        let german = |text: &'static str| catalog.translate(text, 0).into_owned();
        assert_eq!(german("New screenshot"), "Neuer Screenshot");
        assert_eq!(german("Region in 3 s"), "Bereich in 3 s");
        assert_eq!(german("Copied · Saved"), "Kopiert · Gespeichert");
        assert_eq!(german("Uploaded a.png · Link copied"), "a.png hochgeladen · Link kopiert");
        assert_eq!(german("Tags saved · Today"), "Tags gespeichert · Heute");
        assert_eq!(german("Primary display: F9 | Region: disabled"), "Hauptbildschirm: F9 | Bereich: aus");
        assert_eq!(german("Saved holiday · beach.mp4 · 3.0 MB"), "holiday gespeichert · beach.mp4 · 3.0 MB");
        assert_eq!(german(r"C:\Pictures\Copied"), r"C:\Pictures\Copied");
        assert_eq!(german("1920 × 1080"), "1920 × 1080");
    }

    #[test]
    fn numbered_placeholders_reorder_parts_and_reject_invalid_targets() {
        assert!(parse_target("{2} -> {1}", 2).is_some());
        assert!(parse_target("{} -> {}", 2).is_some());
        assert!(parse_target("{1} -> {}", 2).is_none());
        assert!(parse_target("{0} -> {1}", 2).is_none());
        assert!(parse_target("{1} -> {3}", 2).is_none());
        assert!(parse_target("{1} -> {1}", 2).is_none());
        assert!(parse_target("{1}", 2).is_none());
        // Literal template placeholders like {year} stay intact.
        assert!(parse_target("Example {year}/{month} for {}", 1).is_some());

        let zh = Catalog::parse(SIMPLIFIED_CHINESE);
        assert_eq!(
            zh.translate("Packing docs for S3…", 0),
            "正在为 S3 打包 docs…"
        );
        assert_eq!(
            zh.translate("Uploading a.png via POST to example.com…", 0),
            "正在通过 POST 将 a.png 上传到 example.com…"
        );

        let hi = Catalog::parse(HINDI);
        assert_eq!(
            hi.translate("Packing docs for S3…", 0),
            "S3 के लिए docs पैक किया जा रहा है…"
        );
        assert_eq!(
            hi.translate("Restored 2 of 5 history entries", 0),
            "5 में से 2 इतिहास प्रविष्टियाँ बहाल की गईं"
        );
    }

    /// Uses its own translator: other tests run at the same time and read English texts.
    #[test]
    fn switching_languages_changes_texts_and_releases_the_old_ones() {
        let shown = Translator::new();
        let title = || shown.tr("New screenshot".into());
        let loaded = || shown.catalog.read().unwrap().is_some();
        for (position, language) in Language::ALL.into_iter().enumerate() {
            assert_eq!(language as usize, position, "{language:?}");
        }
        assert_eq!(title(), "New screenshot");
        assert!(shown.keywords(&["language"]).is_empty());
        assert!(!loaded());
        for (language, expected) in [
            (Language::German, "Neuer Screenshot"),
            (Language::Spanish, "Nueva captura"),
            (Language::French, "Nouvelle capture"),
            (Language::Portuguese, "Nova captura"),
            (Language::SimplifiedChinese, "新建截图"),
            (Language::Hindi, "नया स्क्रीनशॉट"),
            (Language::Russian, "Новый снимок"),
            (Language::Indonesian, "Tangkapan baru"),
            (Language::Bengali, "নতুন স্ক্রিনশট"),
            (Language::Japanese, "新しいスクリーンショット"),
            (Language::Korean, "새 스크린샷"),
            (Language::German, "Neuer Screenshot"),
        ] {
            assert!(shown.choose(language));
            assert!(!loaded(), "{language:?}");
            assert_eq!(title(), expected);
            assert!(loaded());
            assert_eq!(shown.keywords(&["language"]).len(), 1);
            assert!(!shown.choose(language));
            assert!(loaded());
        }
        assert!(shown.choose(Language::English));
        assert_eq!(title(), "New screenshot");
        assert!(!loaded());
    }

    #[test]
    fn every_language_writes_days_its_own_way() {
        let day = shared::timestamp::Date::new(2026, 12, 31).unwrap();
        for (language, weekday, expected) in [
            (Language::English, "Thursday", "Thursday, 31 Dec 2026"),
            (Language::German, "Donnerstag", "Donnerstag, 31. 12. 2026"),
            (Language::Spanish, "Jueves", "Jueves, 31 dic 2026"),
            (Language::French, "Jeudi", "Jeudi 31 déc. 2026"),
            (Language::Portuguese, "Quinta-feira", "Quinta-feira, 31 dez 2026"),
            (Language::SimplifiedChinese, "星期四", "2026年12月31日 星期四"),
            (Language::Hindi, "गुरुवार", "गुरुवार, 31 दिसंबर 2026"),
            (Language::Russian, "Четверг", "Четверг, 31 дек. 2026"),
            (Language::Indonesian, "Kamis", "Kamis, 31 Des 2026"),
            (Language::Bengali, "বৃহস্পতিবার", "বৃহস্পতিবার, 31 ডিসেম্বর 2026"),
            (Language::Japanese, "木曜日", "2026年12月31日 木曜日"),
            (Language::Korean, "목요일", "2026년 12월 31일 목요일"),
        ] {
            assert_eq!(joined_weekday(language, weekday, &written_date(language, day)), expected);
        }
    }

    /// Texts written directly at the place where they are shown.
    #[test]
    fn literal_texts_have_a_translation() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut folders = vec![root];
        let mut literals = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|kind| kind == "rs")
                    && path.file_name().is_none_or(|name| name != "language.rs")
                {
                    let source = std::fs::read_to_string(&path).unwrap();
                    let texts = ["tr(\"", "group(\""].map(|mark| source.split(mark).skip(1));
                    for after in texts.into_iter().flatten() {
                        let text = after.split('"').next().unwrap();
                        // Names, addresses and signs stay as they are.
                        let word = text.starts_with(|first: char| first.is_ascii_uppercase());
                        if word && !text.contains('\\') {
                            literals.push(text.to_owned());
                        }
                    }
                }
            }
        }
        for (name, content) in ALL_TRANSLATIONS {
            let catalog = Catalog::parse(content);
            let missing: Vec<_> = literals
                .iter()
                .filter(|text| !catalog.exact.contains_key(text.as_str()))
                .cloned()
                .collect();
            assert!(missing.is_empty(), "{name}: no translation for {missing:#?}");
        }
    }
}
