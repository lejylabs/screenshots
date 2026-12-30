//! Translates texts at the moment they are shown. Everything inside the app stays English, so
//! logs, comparisons and tests do not depend on the language. A text without a translation is
//! shown in English.
use gpui::SharedString;
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// `English<tab>German`, one per line; `{}` stands for a part that changes.
const GERMAN: &str = include_str!("language/de.tsv");

static USE_GERMAN: AtomicBool = AtomicBool::new(false);

struct Pattern {
    /// The fixed texts around the changing parts.
    from: Vec<&'static str>,
    to: Vec<&'static str>,
}

struct Catalog {
    exact: HashMap<&'static str, &'static str>,
    patterns: Vec<Pattern>,
}

fn entries() -> impl Iterator<Item = (&'static str, &'static str)> {
    GERMAN.lines().filter_map(|line| line.split_once('\t'))
}

/// Read once, and only when somebody uses it.
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let (patterns, exact): (Vec<_>, Vec<_>) =
            entries().partition(|(from, _)| from.contains("{}"));
        let mut patterns: Vec<_> = patterns
            .into_iter()
            .map(|(from, to)| Pattern {
                from: from.split("{}").collect(),
                to: to.split("{}").collect(),
            })
            .collect();
        // The more a pattern says, the better it fits.
        patterns.sort_by_key(|pattern| {
            std::cmp::Reverse(pattern.from.iter().map(|part| part.len()).sum::<usize>())
        });
        Catalog { exact: exact.into_iter().collect(), patterns }
    })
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
                for (part, fixed) in parts.into_iter().zip(&pattern.to[1..]) {
                    result.push_str(&self.translate(part, depth + 1));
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
    let text = text.into();
    if !USE_GERMAN.load(Ordering::Relaxed) {
        return text;
    }
    let catalog = catalog();
    if let Some(found) = catalog.exact.get(text.as_ref()) {
        return SharedString::new_static(found);
    }
    match catalog.find(&text, 0) {
        Some(Cow::Owned(translated)) => translated.into(),
        _ => text,
    }
}

/// Translated words people may search for, in addition to the English ones.
pub(crate) fn keywords(words: &[&'static str]) -> Vec<SharedString> {
    if !USE_GERMAN.load(Ordering::Relaxed) {
        return Vec::new();
    }
    words.iter().filter_map(|word| catalog().exact.get(word)).map(|word| (*word).into()).collect()
}

/// A day in the way the language writes it.
pub(crate) fn date(day: shared::timestamp::Date) -> String {
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (year, month, number) = (day.year(), day.month(), day.day());
    if USE_GERMAN.load(Ordering::Relaxed) {
        format!("{number}. {month}. {year}")
    } else {
        format!("{number} {} {year}", MONTHS[usize::from(month.unsigned_abs()) - 1])
    }
}

/// Texts for menus of the system.
pub(crate) fn tr_text(text: &str) -> String {
    tr(text.to_owned()).to_string()
}

/// Returns whether shown texts have to be drawn again.
pub(crate) fn choose(language: app_core::Language) -> bool {
    let german = match language {
        app_core::Language::English => false,
        app_core::Language::German => true,
        // Tests must not depend on the computer they run on.
        app_core::Language::System => !cfg!(test) && app_core::system_uses_german(),
    };
    USE_GERMAN.swap(german, Ordering::Relaxed) != german
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_complete_and_keeps_its_changing_parts() {
        let mut seen = std::collections::HashSet::new();
        for (index, line) in GERMAN.lines().enumerate() {
            let line_number = index + 1;
            let (from, to) = line.split_once('\t').unwrap_or_else(|| panic!("line {line_number}"));
            assert!(!from.is_empty() && !to.trim().is_empty(), "line {line_number}");
            assert!(seen.insert(from), "line {line_number} is there twice: {from}");
            assert_eq!(
                from.matches("{}").count(),
                to.matches("{}").count(),
                "line {line_number}: {from}"
            );
            assert!(!from.contains("{}{}"), "line {line_number} is ambiguous");
            // A pattern that begins with anything would also change names and paths.
            assert!(
                !from.starts_with("{}") || from.len() > 6,
                "line {line_number} fits too much: {from}"
            );
        }
        assert!(seen.len() > 600);
    }

    #[test]
    fn whole_lines_patterns_and_joined_messages_are_translated() {
        let german = |text: &'static str| catalog().translate(text, 0).into_owned();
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

    /// Texts written directly at the place where they are shown.
    #[test]
    fn literal_texts_have_a_translation() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut folders = vec![root];
        let mut missing = Vec::new();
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
                        let known = catalog().exact.contains_key(text);
                        // Names, addresses and signs stay as they are.
                        let word = text.starts_with(|first: char| first.is_ascii_uppercase());
                        if !known && word && !text.contains('\\') {
                            missing.push(text.to_owned());
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "no translation for {missing:#?}");
    }
}
