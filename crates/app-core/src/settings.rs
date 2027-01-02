use crate::{CustomTheme, UiTheme};
use anyhow::{Context, Result, ensure};
use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[cfg(test)]
thread_local! {
    static AFTER_BACKUP_LENGTH: std::cell::Cell<Option<Box<dyn FnOnce()>>> = const { std::cell::Cell::new(None) };
    static BACKUP_READ_BUFFER: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
}

pub const DEFAULT_JPEG_QUALITY: u8 = 90;
fn default_jpeg_quality() -> u8 {
    DEFAULT_JPEG_QUALITY
}
fn default_capture_delay() -> u8 {
    3
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredCaptureHotkeys")]
pub struct CaptureHotkeys(pub [String; 6]);

#[derive(Deserialize)]
#[serde(untagged)]
enum StoredCaptureHotkeys {
    Current([String; 6]),
    FiveCommands([String; 5]),
    FourCommands([String; 4]),
    Legacy([String; 3]),
}

impl From<StoredCaptureHotkeys> for CaptureHotkeys {
    fn from(stored: StoredCaptureHotkeys) -> Self {
        match stored {
            StoredCaptureHotkeys::Current(keys) => Self(keys),
            StoredCaptureHotkeys::FiveCommands([primary, region, edit, active, repeat]) => {
                Self([primary, region, edit, active, repeat, String::new()])
            }
            StoredCaptureHotkeys::FourCommands([primary, region, edit, active]) => {
                Self([primary, region, edit, active, String::new(), String::new()])
            }
            StoredCaptureHotkeys::Legacy([primary, region, edit]) => Self([
                primary,
                region,
                edit,
                String::new(),
                String::new(),
                String::new(),
            ]),
        }
    }
}

impl Default for CaptureHotkeys {
    fn default() -> Self {
        Self([
            "Ctrl+Shift+S".into(),
            "Ctrl+Shift+R".into(),
            "Ctrl+Shift+E".into(),
            String::new(),
            String::new(),
            String::new(),
        ])
    }
}

impl CaptureHotkeys {
    pub const LABELS: [&'static str; 6] = [
        "Primary display",
        "Region",
        "New screenshot",
        "Active window",
        "Last region again",
        "Active display",
    ];

    pub fn validated(&self) -> Result<Self> {
        let mut result = Self(std::array::from_fn(|_| String::new()));
        for (index, value) in self.0.iter().enumerate() {
            result.0[index] = canonical_shortcut(value)?;
            ensure!(
                result.0[index].is_empty() || !result.0[..index].contains(&result.0[index]),
                "Two commands cannot use the same shortcut"
            );
        }
        Ok(result)
    }
}

/// One spelling per shortcut; empty means off.
fn canonical_shortcut(value: &str) -> Result<String> {
    ensure!(value.len() <= 64, "Shortcut is too long");
    if value.trim().is_empty() {
        return Ok(String::new());
    }
    let tokens: Vec<_> = value.split('+').map(str::trim).collect();
    let mut modifiers = [false; 4];
    for token in &tokens[..tokens.len() - 1] {
        let position = match token.to_ascii_lowercase().as_str() {
            "ctrl" => 0,
            "alt" => 1,
            "shift" => 2,
            "super" => 3,
            _ => anyhow::bail!("Use Ctrl, Alt, Shift or Super before the key"),
        };
        ensure!(!modifiers[position], "Repeated shortcut modifier");
        modifiers[position] = true;
    }
    let key = tokens.last().unwrap().to_ascii_uppercase();
    let function = key
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .filter(|n| (1..=24).contains(n) && key == format!("F{n}"));
    let character = key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric();
    ensure!(
        character || function.is_some() || key == "PRINTSCREEN",
        "Use a letter, digit, F1–F24 or PrintScreen"
    );
    ensure!(
        !character || modifiers[0] || modifiers[1] || modifiers[3],
        "Letters and digits need Ctrl, Alt or Super"
    );
    let mut parts: Vec<&str> = ["Ctrl", "Alt", "Shift", "Super"]
        .into_iter()
        .zip(modifiers)
        .filter_map(|(name, enabled)| enabled.then_some(name))
        .collect();
    parts.push(if key == "PRINTSCREEN" {
        "PrintScreen"
    } else {
        &key
    });
    Ok(parts.join("+"))
}

/// What an extra shortcut starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutAction {
    Region,
    NewScreenshot,
    ActiveWindow,
    ActiveDisplay,
    PrimaryDisplay,
    LastRegion,
    ScreenText,
    ScreenCode,
    ScreenColor,
    ScreenMeasure,
    PinRegion,
    SeveralAreas,
    Scroll,
    RecordVideo,
    RecordGif,
    RecordSound,
    UploadClipboard,
    OpenApp,
    /// One saved region, on the display with the mouse pointer.
    Preset,
    Series,
    /// Turns every other shortcut off and on again.
    PauseShortcuts,
}

impl ShortcutAction {
    pub const ALL: [Self; 21] = [
        Self::Region,
        Self::NewScreenshot,
        Self::ActiveWindow,
        Self::ActiveDisplay,
        Self::PrimaryDisplay,
        Self::LastRegion,
        Self::ScreenText,
        Self::ScreenCode,
        Self::ScreenColor,
        Self::ScreenMeasure,
        Self::PinRegion,
        Self::SeveralAreas,
        Self::Scroll,
        Self::RecordVideo,
        Self::RecordGif,
        Self::RecordSound,
        Self::UploadClipboard,
        Self::OpenApp,
        Self::Preset,
        Self::Series,
        Self::PauseShortcuts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Region => "Region",
            Self::NewScreenshot => "New screenshot",
            Self::ActiveWindow => "Active window",
            Self::ActiveDisplay => "Active display",
            Self::PrimaryDisplay => "Primary display",
            Self::LastRegion => "Last region again",
            Self::ScreenText => "Copy text from screen",
            Self::ScreenCode => "Read a QR code",
            Self::ScreenColor => "Pick a color",
            Self::ScreenMeasure => "Measure",
            Self::PinRegion => "Pin a region",
            Self::SeveralAreas => "Several areas",
            Self::Scroll => "Scrolling capture",
            Self::RecordVideo => "Record video (again to stop)",
            Self::RecordGif => "Record GIF (again to stop)",
            Self::RecordSound => "Record sound only (again to stop)",
            Self::UploadClipboard => "Upload clipboard",
            Self::OpenApp => "Open the app",
            Self::Preset => "Saved region",
            Self::Series => "Series of screenshots (again to stop)",
            Self::PauseShortcuts => "Pause shortcuts (again to resume)",
        }
    }

    /// Only these produce a file or clipboard image, so only these have an output and upload choice.
    pub fn takes_output(self) -> bool {
        matches!(
            self,
            Self::Region
                | Self::ActiveWindow
                | Self::ActiveDisplay
                | Self::PrimaryDisplay
                | Self::LastRegion
                | Self::SeveralAreas
                | Self::Scroll
                | Self::Preset
        )
    }
}

/// An extra global shortcut with its own task.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomShortcut {
    /// Same spelling as [`CaptureHotkeys`]; empty until keys are recorded.
    #[serde(default)]
    pub keys: String,
    pub action: ShortcutAction,
    /// None follows the general choice.
    #[serde(default)]
    pub output: Option<CaptureOutputProfile>,
    /// Uploads this result even while the general upload is off.
    #[serde(default)]
    pub upload: bool,
    /// Name of the [`RegionPreset`] for [`ShortcutAction::Preset`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub preset: String,
    /// None saves like every screenshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<crate::ImageExportFormat>,
    /// Used instead of the save folder; empty keeps that one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Used instead of the general choice when set, also to leave the effects out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<crate::ImageStyle>,
}

impl CustomShortcut {
    pub const MAX: usize = 16;

    /// Without keys, and with every choice like in general.
    pub fn new(action: ShortcutAction) -> Self {
        Self {
            keys: String::new(),
            action,
            output: None,
            upload: false,
            preset: String::new(),
            format: None,
            folder: String::new(),
            style: None,
        }
    }

    /// Back to the general choices, for an action that makes no picture.
    pub fn clear_output(&mut self) {
        *self = Self {
            keys: std::mem::take(&mut self.keys),
            preset: std::mem::take(&mut self.preset),
            ..Self::new(self.action)
        };
    }

    /// Checks a list on its own; the caller compares it with the six fixed shortcuts.
    pub fn validated(list: Vec<Self>) -> Result<Vec<Self>> {
        ensure!(list.len() <= Self::MAX, "Too many shortcuts");
        let mut result: Vec<Self> = Vec::with_capacity(list.len());
        for mut entry in list {
            entry.keys = canonical_shortcut(&entry.keys)?;
            ensure!(
                entry.preset.len() <= 64 && !entry.preset.chars().any(char::is_control),
                "Use a preset name of 1–64 bytes without control characters"
            );
            ensure!(
                entry.folder.is_empty()
                    || entry.folder.len() <= 4096
                        && !entry.folder.chars().any(char::is_control)
                        && std::path::Path::new(&entry.folder).is_absolute(),
                "Choose the complete path of a folder for a shortcut"
            );
            ensure!(
                entry.keys.is_empty() || result.iter().all(|other| other.keys != entry.keys),
                "Two commands cannot use the same shortcut"
            );
            result.push(entry);
        }
        Ok(result)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct CaptureSettings {
    version: u32,
    pub output_directory: PathBuf,
    #[serde(default)]
    pub theme: UiTheme,
    #[serde(default)]
    pub hotkeys: CaptureHotkeys,
    #[serde(default)]
    pub output_profile: CaptureOutputProfile,
    #[serde(default)]
    pub region_presets: Vec<RegionPreset>,
    #[serde(default = "default_jpeg_quality")]
    pub jpeg_quality: u8,
    #[serde(default)]
    pub export_format: crate::ImageExportFormat,
    #[serde(default)]
    pub filename_template: String,
    #[serde(default = "default_capture_delay")]
    pub capture_delay_seconds: u8,
    #[serde(default)]
    pub upload_task_defaults: [String; 6],
    #[serde(default)]
    pub output_task_profiles: [Option<CaptureOutputProfile>; 6],
    #[serde(default)]
    pub strip_metadata_on_upload: bool,
    #[serde(default)]
    pub preferences: CapturePreferences,
}

/// Size of the picture in the desktop message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessagePreview {
    Off,
    Small,
    #[default]
    Medium,
    Large,
}

impl MessagePreview {
    pub const ALL: [Self; 4] = [Self::Off, Self::Small, Self::Medium, Self::Large];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Small => "Small",
            Self::Medium => "Medium",
            Self::Large => "Large",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenCorner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl ScreenCorner {
    pub const ALL: [Self; 4] = [
        Self::BottomRight,
        Self::BottomLeft,
        Self::TopRight,
        Self::TopLeft,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::BottomRight => "Bottom right",
            Self::BottomLeft => "Bottom left",
            Self::TopRight => "Top right",
            Self::TopLeft => "Top left",
        }
    }
}

/// Outline of the camera in a recording.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameraShape {
    #[default]
    Rectangle,
    Rounded,
    Circle,
}

impl CameraShape {
    pub const ALL: [Self; 3] = [Self::Rectangle, Self::Rounded, Self::Circle];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Rounded => "Rounded corners",
            Self::Circle => "Circle",
        }
    }
}

/// How much detail a video keeps. A GIF has its own colors and ignores this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoQuality {
    Small,
    #[default]
    Normal,
    High,
}

impl VideoQuality {
    pub const ALL: [Self; 3] = [Self::Small, Self::Normal, Self::High];

    pub fn label(self) -> &'static str {
        match self {
            Self::Small => "Small file",
            Self::Normal => "Normal",
            Self::High => "High",
        }
    }
}

/// Language of the texts in the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    German,
    Spanish,
    French,
    Portuguese,
    SimplifiedChinese,
    Hindi,
    Russian,
    Indonesian,
    Bengali,
    Japanese,
    Korean,
    System,
}

impl Language {
    pub const ALL: [Self; 13] = [
        Self::English,
        Self::German,
        Self::Spanish,
        Self::French,
        Self::Portuguese,
        Self::SimplifiedChinese,
        Self::Hindi,
        Self::Russian,
        Self::Indonesian,
        Self::Bengali,
        Self::Japanese,
        Self::Korean,
        Self::System,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Like the system",
            Self::English => "English",
            Self::German => "Deutsch",
            Self::Spanish => "Español",
            Self::French => "Français",
            Self::Portuguese => "Português",
            Self::SimplifiedChinese => "简体中文",
            Self::Hindi => "हिन्दी",
            Self::Russian => "Русский",
            Self::Indonesian => "Bahasa Indonesia",
            Self::Bengali => "বাংলা",
            Self::Japanese => "日本語",
            Self::Korean => "한국어",
        }
    }

    fn legacy_name(self) -> &'static str {
        match self {
            Self::German => "german",
            Self::System => "system",
            // Older versions only know english/german/system; keeping "english" here
            // lets them load the rest of settings.json without losing anything.
            Self::English
            | Self::Spanish
            | Self::French
            | Self::Portuguese
            | Self::SimplifiedChinese
            | Self::Hindi
            | Self::Russian
            | Self::Indonesian
            | Self::Bengali
            | Self::Japanese
            | Self::Korean => "english",
        }
    }

    fn code(self) -> Option<&'static str> {
        match self {
            Self::Spanish => Some("es"),
            Self::French => Some("fr"),
            Self::Portuguese => Some("pt"),
            Self::SimplifiedChinese => Some("zh-Hans"),
            Self::Hindi => Some("hi"),
            Self::Russian => Some("ru"),
            Self::Indonesian => Some("id"),
            Self::Bengali => Some("bn"),
            Self::Japanese => Some("ja"),
            Self::Korean => Some("ko"),
            Self::English | Self::German | Self::System => None,
        }
    }

    fn from_stored(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "english" | "en" => Some(Self::English),
            "german" | "de" => Some(Self::German),
            "spanish" | "es" => Some(Self::Spanish),
            "french" | "fr" => Some(Self::French),
            "portuguese" | "pt" => Some(Self::Portuguese),
            "simplified_chinese" | "zh-hans" | "zh_hans" => Some(Self::SimplifiedChinese),
            "hindi" | "hi" => Some(Self::Hindi),
            "russian" | "ru" => Some(Self::Russian),
            "indonesian" | "id" => Some(Self::Indonesian),
            "bengali" | "bn" => Some(Self::Bengali),
            "japanese" | "ja" => Some(Self::Japanese),
            "korean" | "ko" => Some(Self::Korean),
            "system" => Some(Self::System),
            _ => None,
        }
    }
}

impl Serialize for Language {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let code = self.code();
        let mut map = serializer.serialize_map(Some(1 + usize::from(code.is_some())))?;
        map.serialize_entry("language", self.legacy_name())?;
        if let Some(code) = code {
            map.serialize_entry("language_code", code)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Language;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("language fields")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut language = None;
                let mut code = None;
                while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
                    match key.as_ref() {
                        "language" => {
                            if let Ok(value) = map.next_value::<std::borrow::Cow<'de, str>>() {
                                language = Language::from_stored(&value);
                            }
                        }
                        "language_code" => {
                            if let Ok(value) = map.next_value::<Option<std::borrow::Cow<'de, str>>>()
                                && let Some(value) = value
                            {
                                code = Language::from_stored(&value);
                            }
                        }
                        _ => {
                            let _ = map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(code.or(language).unwrap_or_default())
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

/// Maps a BCP-47 or POSIX locale tag (such as `es-MX`, `zh_CN.UTF-8`, `zh-Hant-TW`) to an app language.
/// Traditional Chinese (`zh-TW`, `zh-HK`, `zh-MO`, `zh-Hant`) falls back to English.
pub fn parse_system_language(tag: &str) -> Language {
    let base = tag.split(['.', '@']).next().unwrap_or("").trim();
    let mut parts = base.split(['-', '_']).filter(|part| !part.is_empty());
    let Some(primary) = parts.next() else {
        return Language::English;
    };
    match primary.to_ascii_lowercase().as_str() {
        "de" => Language::German,
        "es" => Language::Spanish,
        "fr" => Language::French,
        "pt" => Language::Portuguese,
        "hi" => Language::Hindi,
        "ru" => Language::Russian,
        // Old systems write Indonesian as `in`.
        "id" | "in" => Language::Indonesian,
        "bn" => Language::Bengali,
        "ja" => Language::Japanese,
        "ko" => Language::Korean,
        "zh" => {
            let mut simplified = false;
            for subtag in parts {
                match subtag.to_ascii_lowercase().as_str() {
                    "hant" | "tw" | "hk" | "mo" => return Language::English,
                    "hans" | "cn" | "sg" => simplified = true,
                    _ => {}
                }
            }
            if simplified {
                Language::SimplifiedChinese
            } else {
                Language::English
            }
        }
        _ => Language::English,
    }
}

/// Maps a Windows `LANGID` (from `GetUserDefaultUILanguage`) to an app language.
#[cfg(any(target_os = "windows", test))]
pub fn language_from_windows_id(id: u16) -> Language {
    match id & 0x3ff {
        0x07 => Language::German,
        0x0a => Language::Spanish,
        0x0c => Language::French,
        0x16 => Language::Portuguese,
        0x39 => Language::Hindi,
        0x19 => Language::Russian,
        0x21 => Language::Indonesian,
        0x45 => Language::Bengali,
        0x11 => Language::Japanese,
        0x12 => Language::Korean,
        0x04 => match id >> 10 {
            // Simplified Chinese: zh-CN (0x02), zh-SG (0x04), zh-Hans (0x1e).
            // Traditional Chinese (zh-TW 0x01, zh-HK 0x03, zh-MO 0x05, zh-Hant 0x1f) -> English.
            0x02 | 0x04 | 0x1e => Language::SimplifiedChinese,
            _ => Language::English,
        },
        _ => Language::English,
    }
}

/// The app language matching the user's operating system settings.
pub fn system_language() -> Language {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: reads one user setting and has no preconditions.
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        language_from_windows_id(id)
    }
    #[cfg(target_os = "macos")]
    {
        let preferred = objc2_foundation::NSLocale::preferredLanguages();
        if let Some(first) = preferred.firstObject() {
            return parse_system_language(&first.to_string());
        }
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .map(|value| parse_system_language(&value))
            .unwrap_or(Language::English)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty()))
            .map(|value| parse_system_language(&value))
            .unwrap_or(Language::English)
    }
}

/// A microphone or camera the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordingDevice {
    /// The name Windows uses for it.
    pub id: String,
    /// The name people know.
    pub name: String,
}

impl RecordingDevice {
    pub fn is_valid(&self) -> bool {
        !self.id.is_empty()
            && self.id.len() <= 1024
            && self.name.len() <= 512
            && !self.id.chars().chain(self.name.chars()).any(char::is_control)
    }
}

/// How screen recordings are made. Sound and camera are off until the user turns them on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RecordingPreferences {
    pub computer_sound: bool,
    pub microphone: bool,
    /// None uses the default one of the system.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone_device: Option<RecordingDevice>,
    pub camera: bool,
    /// None uses the first one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_device: Option<RecordingDevice>,
    pub camera_corner: ScreenCorner,
    pub camera_shape: CameraShape,
    pub pointer: bool,
    /// Marks the pointer and every click.
    pub highlight_pointer: bool,
    /// 60 instead of 30 pictures per second, 50 in a GIF.
    pub smooth: bool,
    pub quality: VideoQuality,
    /// Used only where the computer can; H.264 otherwise.
    pub h265: bool,
    pub countdown_seconds: u8,
    /// Zero records until it is stopped.
    pub length_seconds: u16,
}

impl Default for RecordingPreferences {
    fn default() -> Self {
        Self {
            computer_sound: false,
            microphone: false,
            microphone_device: None,
            camera: false,
            camera_device: None,
            camera_corner: ScreenCorner::default(),
            camera_shape: CameraShape::default(),
            pointer: true,
            highlight_pointer: false,
            smooth: false,
            quality: VideoQuality::default(),
            h265: false,
            countdown_seconds: 0,
            length_seconds: 0,
        }
    }
}

/// Screenshots of one area at a fixed interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeriesPreferences {
    pub interval_seconds: u16,
    pub count: u16,
}

impl SeriesPreferences {
    /// A forgotten series ends on its own here, so it cannot fill the disk.
    pub const MOST: u16 = 1000;
}

impl Default for SeriesPreferences {
    fn default() -> Self {
        Self { interval_seconds: 5, count: 10 }
    }
}

/// What a server is told as the name of an uploaded file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UploadName {
    /// `screenshot.png`; tells nothing about the picture.
    Neutral,
    File,
    #[default]
    Random,
}

impl UploadName {
    pub const ALL: [Self; 3] = [Self::Neutral, Self::File, Self::Random];

    pub fn label(self) -> &'static str {
        match self {
            Self::Neutral => "Always the same",
            Self::File => "Like the file",
            Self::Random => "Random",
        }
    }

    /// The name to send without its extension; `None` keeps the neutral one.
    pub fn stem(self, file: impl FnOnce() -> String) -> Option<String> {
        match self {
            Self::Neutral => None,
            Self::File => Some(crate::web_file_name(&file())),
            Self::Random => Some(crate::cuid2(24)),
        }
    }
}

/// Choices without their own save path; the whole block is written at once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CapturePreferences {
    #[serde(flatten)]
    pub language: Language,
    /// A finished upload replaces the clipboard with its link.
    pub copy_upload_link: bool,
    /// How that link is written.
    pub link_format: crate::LinkFormat,
    /// Text with `{url}` and `{name}` for [`crate::LinkFormat::Own`].
    pub own_link_format: String,
    /// Sends every quick capture to the chosen destination. Off unless the user turns it on.
    pub upload_after_capture: bool,
    /// Shows the result on the desktop while the app window is closed.
    pub desktop_message: bool,
    pub message_preview: MessagePreview,
    /// Zero keeps the message until it is closed.
    pub message_seconds: u8,
    pub message_corner: ScreenCorner,
    /// Draws the mouse pointer into screenshots. Never used by the screen tools.
    pub capture_pointer: bool,
    /// Leaves out title bar and frame when a window is captured.
    pub window_content_only: bool,
    /// Draws a shadow around a captured window.
    pub window_shadow: bool,
    pub after_capture: crate::AfterCapture,
    /// Opens the link of every finished upload in the browser.
    pub open_upload_link: bool,
    /// Short system sounds after a capture and an upload.
    pub sounds: bool,
    pub series: SeriesPreferences,
    /// The switch of earlier versions; [`Self::validated`] turns it into `folder_template`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub month_folders: bool,
    /// Folders below the save folder, such as `{year}/{month}`; empty saves directly into it.
    pub folder_template: String,
    /// Names while the program is known; empty uses the general pattern.
    pub window_name_template: String,
    pub upload_name: UploadName,
    /// Installed recognition language such as `de-DE`; empty follows the system languages.
    pub text_language: String,
    /// Shows recognized text in a window to correct it.
    pub correct_text: bool,
    /// How the color picker writes a color.
    pub color_format: crate::ColorFormat,
    /// Keeps title and program of the captured window in the library on this computer.
    pub remember_window: bool,
    /// See [`crate::NetworkProxy`]; empty follows the system.
    pub proxy: String,
    pub recording: RecordingPreferences,
    pub style: crate::ImageStyle,
    /// What the watermark dialog showed last.
    pub watermark: crate::Watermark,
    /// New pictures in these folders are added to the library.
    pub watched_folders: Vec<String>,
    /// Also uploads them. Off unless the user turns it on.
    pub upload_watched: bool,
    pub shortcuts: Vec<CustomShortcut>,
    /// Gives the keys to a program that fills a whole display. Off unless the user turns it on.
    pub pause_in_fullscreen: bool,
    /// Color themes made or imported by the user.
    pub themes: Vec<CustomTheme>,
}

impl CapturePreferences {
    /// Whether anything uploads without a command in the app window.
    pub fn uploads_by_itself(&self) -> bool {
        self.upload_after_capture
            || (self.upload_watched && !self.watched_folders.is_empty())
            || self.shortcuts.iter().any(|shortcut| {
                shortcut.upload || shortcut.action == ShortcutAction::UploadClipboard
            })
    }

    /// A backup never turns on sending pictures or starting programs; that stays a decision
    /// made on this computer.
    fn stop_automatic_uploads(&mut self) {
        self.after_capture.stop_programs();
        self.upload_after_capture = false;
        self.upload_watched = false;
        for shortcut in &mut self.shortcuts {
            shortcut.upload = false;
        }
    }

    pub fn validated(mut self) -> Result<Self> {
        self.shortcuts = CustomShortcut::validated(self.shortcuts)?;
        self.after_capture = self.after_capture.validated()?;
        ensure!(
            (1..=3600).contains(&self.series.interval_seconds)
                && (1..=SeriesPreferences::MOST).contains(&self.series.count),
            "A series takes 1–1000 screenshots, one every 1–3600 seconds"
        );
        if std::mem::take(&mut self.month_folders) && self.folder_template.trim().is_empty() {
            self.folder_template = "{year}-{month}".into();
        }
        for template in [&mut self.folder_template, &mut self.window_name_template] {
            *template = template.trim().to_owned();
        }
        crate::validate_capture_folder_template(&self.folder_template)?;
        crate::validate_capture_name_template(&self.window_name_template)?;
        ensure!(
            (self.own_link_format.is_empty() && self.link_format != crate::LinkFormat::Own)
                || crate::LinkFormat::own_is_valid(&self.own_link_format),
            "Your own link format must contain {{url}}"
        );
        self.themes = CustomTheme::validated(self.themes)?;
        self.watermark.validate()?;
        self.proxy = crate::NetworkProxy::parse(&self.proxy)?.as_setting().to_owned();
        ensure!(
            self.recording.countdown_seconds <= 60 && self.recording.length_seconds <= 3600,
            "Recordings can wait 60 seconds and last 60 minutes at most"
        );
        ensure!(
            [&self.recording.microphone_device, &self.recording.camera_device]
                .into_iter()
                .flatten()
                .all(RecordingDevice::is_valid),
            "Invalid recording device"
        );
        ensure!(
            self.watched_folders.len() <= 8
                && self.watched_folders.iter().all(|folder| {
                    folder.len() <= 4096
                        && !folder.chars().any(char::is_control)
                        && std::path::Path::new(folder).is_absolute()
                }),
            "Choose at most 8 folders to watch"
        );
        ensure!(
            self.message_seconds <= 60,
            "The desktop message can stay for at most 60 seconds"
        );
        ensure!(
            self.text_language.len() <= 32
                && self
                    .text_language
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
            "Invalid text recognition language"
        );
        Ok(self)
    }
}

impl Default for CapturePreferences {
    fn default() -> Self {
        Self {
            language: Language::default(),
            copy_upload_link: true,
            link_format: crate::LinkFormat::default(),
            own_link_format: String::new(),
            upload_after_capture: false,
            desktop_message: true,
            message_preview: MessagePreview::default(),
            message_seconds: 6,
            message_corner: ScreenCorner::default(),
            capture_pointer: false,
            window_content_only: false,
            window_shadow: false,
            after_capture: crate::AfterCapture::default(),
            open_upload_link: false,
            sounds: false,
            series: SeriesPreferences::default(),
            month_folders: false,
            folder_template: String::new(),
            window_name_template: String::new(),
            upload_name: UploadName::default(),
            text_language: String::new(),
            remember_window: true,
            proxy: String::new(),
            recording: RecordingPreferences::default(),
            style: crate::ImageStyle::default(),
            watermark: crate::Watermark::default(),
            watched_folders: Vec::new(),
            upload_watched: false,
            shortcuts: Vec::new(),
            pause_in_fullscreen: false,
            correct_text: false,
            color_format: crate::ColorFormat::Hex,
            themes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionPreset {
    pub name: String,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl RegionPreset {
    pub fn new(name: &str, area: crate::PixelRegion) -> Result<Self> {
        let preset = Self {
            name: name.trim().into(),
            x: area.x,
            y: area.y,
            width: area.width,
            height: area.height,
        };
        preset.validate()?;
        Ok(preset)
    }
    pub fn area(&self) -> crate::PixelRegion {
        crate::PixelRegion {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
        }
    }
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.is_empty()
                && self.name.len() <= 64
                && self.name.trim() == self.name
                && !self.name.chars().any(char::is_control),
            "Use a preset name of 1–64 bytes without control characters"
        );
        crate::validate_image_size(self.width, self.height)?;
        ensure!(
            self.x.checked_add(self.width).is_some() && self.y.checked_add(self.height).is_some(),
            "Preset coordinates overflow"
        );
        Ok(())
    }
}

fn validate_region_presets(presets: &[RegionPreset]) -> Result<()> {
    ensure!(
        presets.len() <= 16,
        "At most 16 region presets can be saved"
    );
    for (index, preset) in presets.iter().enumerate() {
        preset.validate()?;
        ensure!(
            !presets[..index]
                .iter()
                .any(|other| other.name == preset.name),
            "Preset names must be unique"
        );
    }
    Ok(())
}

fn validate_upload_task_defaults(defaults: &[String; 6]) -> Result<[String; 6]> {
    let mut result = std::array::from_fn(|_| String::new());
    for (index, value) in defaults.iter().enumerate() {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        ensure!(
            trimmed.len() <= 64 && !trimmed.chars().any(char::is_control),
            "Use a destination name of 1–64 bytes without control characters"
        );
        result[index] = trimmed.to_string();
    }
    Ok(result)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureOutputProfile {
    CopyOnly,
    SaveOnly,
    #[default]
    SaveAndCopy,
    AnnotateFirst,
}

impl CaptureOutputProfile {
    pub const ALL: [Self; 4] = [
        Self::CopyOnly,
        Self::SaveOnly,
        Self::SaveAndCopy,
        Self::AnnotateFirst,
    ];
    pub const LABELS: [&'static str; 4] = [
        "Copy only",
        "Save only",
        "Save and copy (default)",
        "Annotate first",
    ];

    pub fn copies(self) -> bool {
        matches!(self, Self::CopyOnly | Self::SaveAndCopy)
    }
    pub fn saves(self) -> bool {
        matches!(self, Self::SaveOnly | Self::SaveAndCopy)
    }
    /// Copying and saving as two switches; a capture without a result is no choice.
    pub fn from_switches(copy: bool, save: bool) -> Option<Self> {
        match (copy, save) {
            (true, true) => Some(Self::SaveAndCopy),
            (true, false) => Some(Self::CopyOnly),
            (false, true) => Some(Self::SaveOnly),
            (false, false) => None,
        }
    }
    pub fn requires_single_image(self) -> bool {
        matches!(self, Self::CopyOnly | Self::AnnotateFirst)
    }
    pub fn label(self) -> &'static str {
        Self::LABELS[Self::ALL
            .iter()
            .position(|profile| *profile == self)
            .unwrap()]
    }
}

static TEST_FOLDER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

impl CaptureSettings {
    /// Worker-side, bounded folder creation. Unix commits each new parent entry;
    /// Windows namespace/power-loss acceptance remains separate.
    pub fn ensure_output_directory(path: &Path) -> Result<()> {
        crate::history::ensure_storage_directory(path)
    }
    pub fn for_directory(output_directory: PathBuf) -> Result<Self> {
        ensure!(
            output_directory.is_absolute(),
            "The save folder must be an absolute path"
        );
        Ok(Self {
            version: 1,
            output_directory,
            theme: UiTheme::default(),
            hotkeys: CaptureHotkeys::default(),
            output_profile: CaptureOutputProfile::default(),
            region_presets: Vec::new(),
            jpeg_quality: DEFAULT_JPEG_QUALITY,
            export_format: crate::ImageExportFormat::default(),
            filename_template: String::new(),
            capture_delay_seconds: default_capture_delay(),
            upload_task_defaults: std::array::from_fn(|_| String::new()),
            output_task_profiles: [None; 6],
            strip_metadata_on_upload: false,
            preferences: CapturePreferences::default(),
        })
    }

    pub fn with_theme(mut self, theme: UiTheme) -> Self {
        self.theme = theme;
        self
    }

    pub fn with_capture_delay(mut self, seconds: u8) -> Result<Self> {
        ensure!(
            (1..=60).contains(&seconds),
            "Capture delay must be between 1 and 60 seconds"
        );
        self.capture_delay_seconds = seconds;
        Ok(self)
    }

    pub fn with_hotkeys(mut self, hotkeys: CaptureHotkeys) -> Result<Self> {
        self.hotkeys = hotkeys.validated()?;
        Ok(self)
    }

    pub fn with_output_profile(mut self, profile: CaptureOutputProfile) -> Self {
        self.output_profile = profile;
        self
    }

    pub fn with_region_presets(mut self, presets: Vec<RegionPreset>) -> Result<Self> {
        validate_region_presets(&presets)?;
        self.region_presets = presets;
        Ok(self)
    }

    pub fn with_jpeg_quality(mut self, quality: u8) -> Result<Self> {
        ensure!(
            (1..=100).contains(&quality),
            "JPEG quality must be between 1 and 100"
        );
        self.jpeg_quality = quality;
        Ok(self)
    }

    pub fn with_export_format(mut self, format: crate::ImageExportFormat) -> Self {
        self.export_format = format;
        self
    }

    pub fn with_filename_template(mut self, template: String) -> Result<Self> {
        crate::validate_capture_name_template(&template)?;
        self.filename_template = template.trim().to_owned();
        Ok(self)
    }

    pub fn with_upload_task_defaults(mut self, defaults: [String; 6]) -> Result<Self> {
        self.upload_task_defaults = validate_upload_task_defaults(&defaults)?;
        Ok(self)
    }

    pub fn with_output_task_profiles(
        mut self,
        profiles: [Option<CaptureOutputProfile>; 6],
    ) -> Self {
        self.output_task_profiles = profiles;
        self
    }

    pub fn with_strip_metadata_on_upload(mut self, strip: bool) -> Self {
        self.strip_metadata_on_upload = strip;
        self
    }

    pub fn with_preferences(mut self, preferences: CapturePreferences) -> Self {
        self.preferences = preferences;
        self
    }

    /// Tests keep every settings file of this process in `folder`, never in the user's own.
    #[doc(hidden)]
    pub fn use_test_folder(folder: PathBuf) {
        let _ = TEST_FOLDER.set(folder);
    }

    pub(crate) fn config_path() -> Result<PathBuf> {
        if let Some(folder) = TEST_FOLDER.get() {
            return Ok(folder.join("settings.json"));
        }
        Ok(crate::app_folder(directories::ProjectDirs::config_dir)
            .context("Application settings folder is unavailable")?
            .join("settings.json"))
    }

    pub fn load() -> Result<Self> {
        let config = Self::config_path()?;
        let default = UserDirs::new()
            .and_then(|dirs| dirs.picture_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| config.parent().unwrap().join("captures"))
            .join("Screenshots");
        Self::load_at(&config, default)
    }

    fn load_at(path: &Path, default: PathBuf) -> Result<Self> {
        match Self::read_file(path) {
            Ok(settings) => Ok(settings),
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|error| error.kind() == std::io::ErrorKind::NotFound) =>
            {
                Self::for_directory(default)
            }
            Err(error) => Err(error),
        }
    }

    fn read_file(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(65537).read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "Settings file is too large");
        let settings: Self = serde_json::from_slice(&bytes).context("Could not read settings")?;
        ensure!(settings.version == 1, "Unsupported settings version");
        Ok(Self::for_directory(settings.output_directory)?
            .with_theme(settings.theme)
            .with_hotkeys(settings.hotkeys)?
            .with_output_profile(settings.output_profile)
            .with_region_presets(settings.region_presets)?
            .with_jpeg_quality(settings.jpeg_quality)?
            .with_export_format(settings.export_format)
            .with_filename_template(settings.filename_template)?
            .with_capture_delay(settings.capture_delay_seconds)?
            .with_upload_task_defaults(settings.upload_task_defaults)?
            .with_output_task_profiles(settings.output_task_profiles)
            .with_strip_metadata_on_upload(settings.strip_metadata_on_upload)
            .with_preferences(settings.preferences.validated()?))
    }

    /// Write a settings backup without secrets, uploads or overwriting.
    pub fn export(&self, path: &Path) -> Result<()> {
        self.export_at_with_formats(path, Some(crate::CaptureFormatSettings::load()?))
    }

    /// Export a supplied catalog snapshot without resolving user configuration.
    pub fn export_with_formats(
        &self,
        path: &Path,
        formats: crate::CaptureFormatSettings,
    ) -> Result<()> {
        self.export_at_with_formats(path, Some(formats))
    }

    #[cfg(test)]
    fn export_at(&self, path: &Path) -> Result<()> {
        self.export_at_with_formats(path, None)
    }

    fn export_at_with_formats(
        &self,
        path: &Path,
        formats: Option<crate::CaptureFormatSettings>,
    ) -> Result<()> {
        self.validate_backup()?;
        let mut value = serde_json::to_value(self)?;
        if let Some(formats) = formats {
            value["capture_formats"] = serde_json::to_value(formats)?;
        }
        let bytes = serde_json::to_vec_pretty(&value)?;
        ensure!(bytes.len() <= 65536, "Settings backup exceeds 64 KiB");
        let parent = path.parent().context("Invalid settings backup path")?;
        crate::history::ensure_storage_directory(parent)?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    anyhow::anyhow!(
                        "The file already exists. Choose a new name; existing files are never overwritten."
                    )
                } else {
                    error.into()
                }
            })?;
        let result = (|| -> Result<()> {
            file.write_all(&bytes)?;
            file.sync_all()?;
            Ok(())
        })();
        if result.is_err() {
            drop(file);
            let _ = fs::remove_file(path);
        }
        result
    }

    /// Load a settings backup. If the saved folder is missing, keep `fallback`.
    /// Returns `(settings, folder_kept)`.
    pub fn import(path: &Path, fallback: PathBuf) -> Result<(Self, bool)> {
        Self::import_at(path, fallback)
    }

    /// Parse one bounded backup snapshot. Applying its two files is explicit, and
    /// callers must report a format-catalog failure separately after settings save.
    pub fn import_with_formats(
        path: &Path,
        fallback: PathBuf,
    ) -> Result<(Self, bool, Option<crate::CaptureFormatSettings>)> {
        #[derive(Deserialize)]
        struct Formats {
            #[serde(default)]
            capture_formats: Option<crate::CaptureFormatSettings>,
        }
        ensure!(
            path.metadata()?.is_file(),
            "Settings backup must be a regular file"
        );
        let (mut file, identity) = crate::FileIdentity::open(path)?;
        let admitted_len = file.metadata()?.len();
        ensure!(admitted_len <= 65536, "Settings backup exceeds 64 KiB");
        #[cfg(test)]
        AFTER_BACKUP_LENGTH.with(|hook| {
            if let Some(after_length) = hook.take() {
                after_length();
            }
        });
        let mut bytes = Vec::with_capacity(usize::try_from(admitted_len)?);
        (&mut file).take(admitted_len).read_to_end(&mut bytes)?;
        #[cfg(test)]
        BACKUP_READ_BUFFER.with(|observed| observed.set(Some((bytes.len(), bytes.capacity()))));
        ensure!(bytes.len() <= 65536, "Settings backup exceeds 64 KiB");
        identity.verify_file(&file)?;
        let mut settings: Self = serde_json::from_slice(&bytes)?;
        settings.preferences.after_capture.drop_foreign_programs();
        settings.validate_backup()?;
        settings.hotkeys = settings.hotkeys.validated()?;
        settings.preferences = settings.preferences.validated()?;
        settings.preferences.stop_automatic_uploads();
        settings.filename_template = settings.filename_template.trim().to_owned();
        settings.upload_task_defaults =
            validate_upload_task_defaults(&settings.upload_task_defaults)?;
        let formats: Formats = serde_json::from_slice(&bytes)?;
        let kept = !settings.output_directory.is_dir();
        if kept {
            ensure!(
                fallback.is_absolute(),
                "The save folder must be an absolute path"
            );
            settings.output_directory = fallback;
        }
        Ok((settings, kept, formats.capture_formats))
    }

    fn import_at(path: &Path, fallback: PathBuf) -> Result<(Self, bool)> {
        let mut settings = Self::read_file(path)?;
        settings.validate_backup()?;
        settings.preferences.stop_automatic_uploads();
        if settings.output_directory.is_dir() {
            return Ok((settings, false));
        }
        ensure!(
            fallback.is_absolute(),
            "The save folder must be an absolute path"
        );
        settings.output_directory = fallback;
        Ok((settings, true))
    }

    fn validate_backup(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported settings version");
        ensure!(
            (1..=60).contains(&self.capture_delay_seconds),
            "Capture delay must be between 1 and 60 seconds"
        );
        self.hotkeys.validated()?;
        validate_region_presets(&self.region_presets)?;
        crate::validate_capture_name_template(&self.filename_template)?;
        ensure!(
            (1..=100).contains(&self.jpeg_quality),
            "JPEG quality must be between 1 and 100"
        );
        ensure!(self.output_directory.is_absolute(), "Invalid save folder");
        validate_upload_task_defaults(&self.upload_task_defaults)?;
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        self.save_at(&Self::config_path()?)
    }

    /// Persist to an explicit worker-side configuration path.
    pub fn save_at(&self, path: &Path) -> Result<()> {
        ensure!(
            (1..=60).contains(&self.capture_delay_seconds),
            "Capture delay must be between 1 and 60 seconds"
        );
        self.hotkeys.validated()?;
        validate_region_presets(&self.region_presets)?;
        crate::validate_capture_name_template(&self.filename_template)?;
        ensure!(
            (1..=100).contains(&self.jpeg_quality),
            "JPEG quality must be between 1 and 100"
        );
        ensure!(self.output_directory.is_absolute(), "Invalid save folder");
        validate_upload_task_defaults(&self.upload_task_defaults)?;
        ensure!(
            self.output_directory.is_dir(),
            "The selected save folder does not exist"
        );
        let parent = path.parent().context("Invalid settings path")?;
        crate::history::ensure_storage_directory(parent)?;
        let temporary = parent.join(format!("settings-{}.part", uuid::Uuid::new_v4()));
        let result = (|| -> Result<()> {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&serde_json::to_vec_pretty(self)?)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

#[cfg(test)]
#[path = "settings_format_backup_tests.rs"]
mod format_backup_tests;
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_switches_map_to_stored_profiles_and_never_to_nothing() {
        for profile in CaptureOutputProfile::ALL {
            let found = CaptureOutputProfile::from_switches(profile.copies(), profile.saves());
            let expected = (profile != CaptureOutputProfile::AnnotateFirst).then_some(profile);
            assert_eq!(found, expected);
        }
    }

    #[test]
    fn capture_delay_persists_preserves_preferences_and_rejects_invalid_settings() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-delay-settings-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");
        let preset = RegionPreset::new(
            "Small",
            crate::PixelRegion {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            },
        )?;
        for seconds in [1, 5, 60] {
            CaptureSettings::for_directory(root.clone())?
                .with_theme(UiTheme::Oldschool)
                .with_output_profile(CaptureOutputProfile::CopyOnly)
                .with_region_presets(vec![preset.clone()])?
                .with_jpeg_quality(73)?
                .with_export_format(crate::ImageExportFormat::WebP)
                .with_filename_template("Shot-{date}".into())?
                .with_capture_delay(seconds)?
                .save_at(&path)?;
            let loaded = CaptureSettings::load_at(&path, root.clone())?;
            assert_eq!(loaded.capture_delay_seconds, seconds);
            assert_eq!(loaded.theme, UiTheme::Oldschool);
            assert_eq!(loaded.output_profile, CaptureOutputProfile::CopyOnly);
            assert_eq!(loaded.region_presets, vec![preset.clone()]);
            assert_eq!(loaded.jpeg_quality, 73);
            assert_eq!(loaded.export_format, crate::ImageExportFormat::WebP);
            assert_eq!(loaded.filename_template, "Shot-{date}");
            loaded.with_theme(UiTheme::Dark).save_at(&path)?;
            assert_eq!(
                CaptureSettings::load_at(&path, root.clone())?.capture_delay_seconds,
                seconds
            );
        }
        let before = fs::read(&path)?;
        for seconds in [0, 61, 255] {
            assert!(
                CaptureSettings::for_directory(root.clone())?
                    .with_capture_delay(seconds)
                    .is_err()
            );
            let mut invalid = CaptureSettings::for_directory(root.clone())?;
            invalid.capture_delay_seconds = seconds;
            assert!(invalid.save_at(&path).is_err());
            assert_eq!(fs::read(&path)?, before);
            let mut stored: serde_json::Value = serde_json::from_slice(&before)?;
            stored["capture_delay_seconds"] = seconds.into();
            fs::write(&path, serde_json::to_vec(&stored)?)?;
            assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
            fs::write(&path, &before)?;
        }
        let mut legacy: serde_json::Value = serde_json::from_slice(&before)?;
        legacy
            .as_object_mut()
            .unwrap()
            .remove("capture_delay_seconds");
        fs::write(&path, serde_json::to_vec(&legacy)?)?;
        assert_eq!(
            CaptureSettings::load_at(&path, root.clone())?.capture_delay_seconds,
            3
        );
        fs::remove_file(path)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn filename_templates_persist_validate_and_default_for_legacy_settings() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-name-settings-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");
        CaptureSettings::for_directory(root.clone())?
            .with_jpeg_quality(73)?
            .with_export_format(crate::ImageExportFormat::WebP)
            .with_filename_template(" Shot-{date}_{time} ".into())?
            .save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert_eq!(loaded.filename_template, "Shot-{date}_{time}");
        assert_eq!(loaded.jpeg_quality, 73);
        assert_eq!(loaded.export_format, crate::ImageExportFormat::WebP);
        loaded.with_theme(UiTheme::Oldschool).save_at(&path)?;
        assert_eq!(
            CaptureSettings::load_at(&path, root.clone())?.filename_template,
            "Shot-{date}_{time}"
        );
        let before = fs::read(&path)?;
        let mut invalid = CaptureSettings::load_at(&path, root.clone())?;
        invalid.filename_template = "../outside".into();
        assert!(invalid.save_at(&path).is_err());
        assert_eq!(fs::read(&path)?, before);
        let mut stored: serde_json::Value = serde_json::from_slice(&before)?;
        stored["filename_template"] = "{unknown}".into();
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
        stored.as_object_mut().unwrap().remove("filename_template");
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(
            CaptureSettings::load_at(&path, root.clone())?
                .filename_template
                .is_empty()
        );
        fs::remove_file(path)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn export_format_round_trips_defaults_and_rejects_unknown_values() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-format-settings-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");
        for format in crate::ImageExportFormat::ALL {
            CaptureSettings::for_directory(root.clone())?
                .with_jpeg_quality(73)?
                .with_output_profile(CaptureOutputProfile::CopyOnly)
                .with_export_format(format)
                .save_at(&path)?;
            let loaded = CaptureSettings::load_at(&path, root.clone())?;
            assert_eq!(loaded.export_format, format);
            assert_eq!(loaded.jpeg_quality, 73);
            assert_eq!(loaded.output_profile, CaptureOutputProfile::CopyOnly);
            loaded.with_theme(UiTheme::Oldschool).save_at(&path)?;
            assert_eq!(
                CaptureSettings::load_at(&path, root.clone())?.export_format,
                format
            );
            assert_eq!(
                crate::ImageExportFormat::from_path(Path::new(&format!(
                    "image.{}",
                    format.extension()
                )))
                .unwrap(),
                format
            );
        }
        let mut legacy: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        legacy.as_object_mut().unwrap().remove("export_format");
        fs::write(&path, serde_json::to_vec(&legacy)?)?;
        assert_eq!(
            CaptureSettings::load_at(&path, root.clone())?.export_format,
            crate::ImageExportFormat::Png
        );
        legacy["export_format"] = "gif".into();
        fs::write(&path, serde_json::to_vec(&legacy)?)?;
        assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
        fs::remove_file(path)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn jpeg_quality_persists_rejects_invalid_files_and_defaults_for_older_settings() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-jpeg-settings-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let config = root.join("settings.json");
        let preset = RegionPreset::new(
            "Small",
            crate::PixelRegion {
                x: 0,
                y: 0,
                width: 3,
                height: 2,
            },
        )?;
        for quality in [1, 73, 100] {
            CaptureSettings::for_directory(root.clone())?
                .with_theme(UiTheme::Oldschool)
                .with_output_profile(CaptureOutputProfile::CopyOnly)
                .with_region_presets(vec![preset.clone()])?
                .with_jpeg_quality(quality)?
                .save_at(&config)?;
            let loaded = CaptureSettings::load_at(&config, root.clone())?;
            assert_eq!(loaded.jpeg_quality, quality);
            assert_eq!(loaded.region_presets, std::slice::from_ref(&preset));
            assert_eq!(loaded.output_profile, CaptureOutputProfile::CopyOnly);
            loaded.with_theme(UiTheme::Dark).save_at(&config)?;
            assert_eq!(
                CaptureSettings::load_at(&config, root.clone())?.jpeg_quality,
                quality
            );
        }
        let before = fs::read(&config)?;
        for quality in [0, 101, 255] {
            assert!(
                CaptureSettings::for_directory(root.clone())?
                    .with_jpeg_quality(quality)
                    .is_err()
            );
            let mut invalid = CaptureSettings::load_at(&config, root.clone())?;
            invalid.jpeg_quality = quality;
            assert!(invalid.save_at(&config).is_err());
            assert_eq!(fs::read(&config)?, before);
            let mut stored: serde_json::Value = serde_json::from_slice(&before)?;
            stored["jpeg_quality"] = quality.into();
            fs::write(&config, serde_json::to_vec(&stored)?)?;
            assert!(CaptureSettings::load_at(&config, root.clone()).is_err());
            fs::write(&config, &before)?;
        }
        let mut legacy: serde_json::Value = serde_json::from_slice(&before)?;
        legacy.as_object_mut().unwrap().remove("jpeg_quality");
        fs::write(&config, serde_json::to_vec(&legacy)?)?;
        assert_eq!(
            CaptureSettings::load_at(&config, root.clone())?.jpeg_quality,
            90
        );
        fs::remove_file(config)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn region_presets_round_trip_validate_and_keep_other_settings() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-preset-settings-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let config = root.join("settings.json");
        let preset = RegionPreset::new(
            " Small ",
            crate::PixelRegion {
                x: 10,
                y: 20,
                width: 30,
                height: 40,
            },
        )?;
        assert_eq!(preset.name, "Small");
        CaptureSettings::for_directory(root.clone())?
            .with_output_profile(CaptureOutputProfile::CopyOnly)
            .with_region_presets(vec![preset.clone()])?
            .save_at(&config)?;
        let loaded = CaptureSettings::load_at(&config, root.clone())?;
        assert_eq!(loaded.region_presets, std::slice::from_ref(&preset));
        assert_eq!(loaded.output_profile, CaptureOutputProfile::CopyOnly);
        let presets = loaded.region_presets.clone();
        loaded
            .with_theme(UiTheme::Oldschool)
            .with_output_profile(CaptureOutputProfile::SaveOnly)
            .save_at(&config)?;
        let loaded = CaptureSettings::load_at(&config, root.clone())?;
        assert_eq!(loaded.region_presets, presets);
        assert_eq!(loaded.theme, UiTheme::Oldschool);
        let before = fs::read(&config)?;
        let mut invalid = CaptureSettings::load_at(&config, root.clone())?;
        invalid.region_presets = vec![preset.clone(); 2];
        assert!(invalid.save_at(&config).is_err());
        assert_eq!(fs::read(&config)?, before);
        for name in ["", "\n", "bad\nname", &"x".repeat(65)] {
            assert!(RegionPreset::new(name, preset.area()).is_err());
        }
        for area in [
            crate::PixelRegion {
                width: 0,
                ..preset.area()
            },
            crate::PixelRegion {
                x: u32::MAX,
                ..preset.area()
            },
            crate::PixelRegion {
                width: u32::MAX,
                height: u32::MAX,
                ..preset.area()
            },
        ] {
            assert!(RegionPreset::new("Invalid", area).is_err());
        }
        let presets: Vec<_> = (0..16)
            .map(|index| RegionPreset::new(&format!("Region {index}"), preset.area()).unwrap())
            .collect();
        let mut settings =
            CaptureSettings::for_directory(root.clone())?.with_region_presets(presets)?;
        settings.save_at(&config)?;
        settings.region_presets.push(preset);
        assert!(settings.save_at(&config).is_err());
        let mut legacy: serde_json::Value = serde_json::from_slice(&before)?;
        legacy["region_presets"][0]["width"] = 0.into();
        fs::write(&config, serde_json::to_vec(&legacy)?)?;
        assert!(CaptureSettings::load_at(&config, root.clone()).is_err());
        legacy.as_object_mut().unwrap().remove("region_presets");
        fs::write(&config, serde_json::to_vec(&legacy)?)?;
        assert!(
            CaptureSettings::load_at(&config, root.clone())?
                .region_presets
                .is_empty()
        );
        fs::remove_file(config)?;
        fs::remove_dir(root)?;
        Ok(())
    }
    #[test]
    fn legacy_hotkeys_keep_bindings_and_active_window_starts_disabled() -> Result<()> {
        let legacy: CaptureHotkeys = serde_json::from_str(r#"["Alt+Q","","Ctrl+F9"]"#)?;
        assert_eq!(legacy.0, ["Alt+Q", "", "Ctrl+F9", "", "", ""]);
        let four: CaptureHotkeys = serde_json::from_str(r#"["Alt+Q","","Ctrl+F9","Alt+W"]"#)?;
        assert_eq!(four.0, ["Alt+Q", "", "Ctrl+F9", "Alt+W", "", ""]);
        let five: CaptureHotkeys =
            serde_json::from_str(r#"["Alt+Q","","Ctrl+F9","Alt+W","Alt+R"]"#)?;
        assert_eq!(five.0, ["Alt+Q", "", "Ctrl+F9", "Alt+W", "Alt+R", ""]);
        assert!(CaptureHotkeys::default().0[4].is_empty());
        assert!(CaptureHotkeys::default().0[3].is_empty());
        assert!(CaptureHotkeys::default().0[5].is_empty());
        let mut current = legacy;
        current.0[3] = "Ctrl+Alt+W".into();
        current.0[4] = "Alt+R".into();
        current.0[5] = "Alt+D".into();
        assert_eq!(
            serde_json::from_slice::<CaptureHotkeys>(&serde_json::to_vec(&current)?)?,
            current
        );
        current.0[5] = current.0[0].clone();
        assert!(current.validated().is_err());
        current.0[5] = "Alt+D".into();
        current.0[3] = "alt+q".into();
        assert!(current.validated().is_err());
        assert!(serde_json::from_str::<CaptureHotkeys>(r#"["Q","R"]"#).is_err());
        Ok(())
    }
    #[test]
    fn output_profiles_round_trip_preserve_other_settings_and_reject_unknown_values() -> Result<()>
    {
        let dir = std::env::temp_dir().join(format!(
            "shotlet-output-profiles-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&dir)?;
        let path = dir.join("settings.json");
        let hotkeys = CaptureHotkeys([
            "Alt+Q".into(),
            "".into(),
            "Ctrl+F9".into(),
            "".into(),
            "".into(),
            String::new(),
        ]);
        for profile in CaptureOutputProfile::ALL {
            CaptureSettings::for_directory(dir.clone())?
                .with_hotkeys(hotkeys.clone())?
                .with_theme(UiTheme::Oldschool)
                .with_output_profile(profile)
                .save_at(&path)?;
            let restored = CaptureSettings::load_at(&path, dir.clone())?;
            assert_eq!(restored.output_profile, profile);
            assert_eq!(restored.hotkeys, hotkeys);
            assert_eq!(restored.theme, UiTheme::Oldschool);
            let mut invalid_folder = restored;
            invalid_folder.output_directory = dir.join("missing");
            assert!(invalid_folder.save_at(&path).is_err());
            assert_eq!(
                CaptureSettings::load_at(&path, dir.clone())?.output_profile,
                profile
            );
        }
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"version":1,"output_directory":dir}))?,
        )?;
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.output_profile,
            CaptureOutputProfile::SaveAndCopy
        );
        fs::write(
            &path,
            serde_json::to_vec(
                &serde_json::json!({"version":1,"output_directory":dir,"output_profile":"upload"}),
            )?,
        )?;
        assert!(CaptureSettings::load_at(&path, dir.clone()).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn shortcuts_validate_normalize_and_reject_duplicates() -> Result<()> {
        let keys = CaptureHotkeys([
            " shift + ctrl + q ".into(),
            "PrintScreen".into(),
            "".into(),
            "".into(),
            "".into(),
            String::new(),
        ])
        .validated()?;
        assert_eq!(keys.0, ["Ctrl+Shift+Q", "PrintScreen", "", "", "", ""]);
        for invalid in [
            "Q",
            "Shift+Q",
            "Ctrl+Ctrl+Q",
            "Ctrl++Q",
            "Ctrl+Q+Alt",
            "Ctrl+F25",
            "Ctrl+F01",
            "Ctrl+é",
            "Ctrl+Enter",
        ] {
            assert!(
                CaptureHotkeys([
                    invalid.into(),
                    "".into(),
                    "".into(),
                    "".into(),
                    "".into(),
                    String::new()
                ])
                .validated()
                .is_err(),
                "{invalid}"
            );
        }
        assert!(
            CaptureHotkeys([
                "ctrl+shift+q".into(),
                "Shift+Ctrl+Q".into(),
                "".into(),
                "".into(),
                "".into(),
                String::new(),
            ])
            .validated()
            .is_err()
        );
        assert!(
            CaptureHotkeys([
                " ".repeat(65),
                "".into(),
                "".into(),
                "".into(),
                "".into(),
                String::new()
            ])
            .validated()
            .is_err()
        );
        assert!(
            CaptureHotkeys([
                "".into(),
                "".into(),
                "".into(),
                "".into(),
                "".into(),
                String::new()
            ])
            .validated()
            .is_ok()
        );
        Ok(())
    }

    #[test]
    fn shortcut_settings_survive_other_preferences_and_failed_save() -> Result<()> {
        let dir =
            std::env::temp_dir().join(format!("shotlet-hotkeys-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("settings.json");
        let hotkeys = CaptureHotkeys([
            "Ctrl+Alt+Q".into(),
            "F12".into(),
            "".into(),
            "".into(),
            "".into(),
            "Alt+D".into(),
        ]);
        CaptureSettings::for_directory(dir.clone())?
            .with_hotkeys(hotkeys.clone())?
            .save_at(&path)?;
        let mut restored = CaptureSettings::load_at(&path, dir.clone())?;
        restored.theme = UiTheme::Oldschool;
        restored.save_at(&path)?;
        let bytes = fs::read(&path)?;
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.hotkeys,
            hotkeys
        );
        restored.hotkeys.0[0] = "F12".into();
        assert!(restored.save_at(&path).is_err());
        assert_eq!(fs::read(&path)?, bytes);
        restored.hotkeys = hotkeys.clone();
        restored.output_directory = dir.join("missing");
        assert!(restored.save_at(&path).is_err());
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.hotkeys,
            hotkeys
        );
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"version":1,"output_directory":dir}))?,
        )?;
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.hotkeys,
            CaptureHotkeys::default()
        );
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn folder_settings_survive_restart_and_replacement() -> Result<()> {
        let dir =
            std::env::temp_dir().join(format!("shotlet-settings-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(dir.join("first"))?;
        fs::create_dir_all(dir.join("second"))?;
        let path = dir.join("settings.json");
        let first = dir.join("first");
        assert_eq!(
            CaptureSettings::load_at(&path, first.clone())?.output_directory,
            first
        );
        CaptureSettings::for_directory(first)?.save_at(&path)?;
        let second = dir.join("second");
        CaptureSettings::for_directory(second.clone())?.save_at(&path)?;
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.output_directory,
            second
        );
        fs::write(&path, br#"{"version":1,"output_directory":"relative"}"#)?;
        assert!(CaptureSettings::load_at(&path, dir.clone()).is_err());
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn themes_round_trip_and_older_settings_keep_working() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("shotlet-themes-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        let path = dir.join("settings.json");
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.theme,
            UiTheme::Classic
        );
        for theme in [UiTheme::Dark, UiTheme::AyuLight, UiTheme::Custom(3), UiTheme::Classic] {
            CaptureSettings::for_directory(dir.clone())?
                .with_theme(theme)
                .save_at(&path)?;
            let restored = CaptureSettings::load_at(&path, dir.clone())?;
            assert_eq!(restored.theme, theme);
            assert_eq!(restored.output_directory, dir);
        }
        let saved = serde_json::from_slice::<serde_json::Value>(&fs::read(&path)?)?;
        assert_eq!(saved["theme"], "classic");
        // Written by versions in which Dark was the default.
        let mut dark = serde_json::json!({"version": 1, "output_directory": dir});
        dark["theme"] = "default".into();
        fs::write(&path, serde_json::to_vec(&dark)?)?;
        assert_eq!(
            CaptureSettings::load_at(&path, dir.clone())?.theme,
            UiTheme::Dark
        );
        for theme in [None, Some("zed"), Some("future_theme"), Some("safelight")] {
            let mut value = serde_json::json!({"version": 1, "output_directory": dir});
            if let Some(theme) = theme {
                value["theme"] = theme.into();
            }
            fs::write(&path, serde_json::to_vec(&value)?)?;
            assert_eq!(
                CaptureSettings::load_at(&path, dir.clone())?.theme,
                UiTheme::Classic
            );
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn no_import_turns_on_automatic_uploads() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("shotlet-import-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        let backup = dir.join("backup.json");
        let preferences = CapturePreferences {
            upload_after_capture: true,
            upload_watched: true,
            watched_folders: vec![dir.to_str().unwrap().into()],
            shortcuts: vec![CustomShortcut {
                keys: "Ctrl+Alt+U".into(),
                upload: true,
                ..CustomShortcut::new(ShortcutAction::Region)
            }],
            ..Default::default()
        };
        assert!(preferences.uploads_by_itself());
        CaptureSettings::for_directory(dir.clone())?
            .with_preferences(preferences.clone())
            .export_at(&backup)?;
        let (plain, _) = CaptureSettings::import(&backup, dir.clone())?;
        let (with_formats, _, _) = CaptureSettings::import_with_formats(&backup, dir.clone())?;
        for imported in [plain.preferences, with_formats.preferences] {
            assert!(!imported.uploads_by_itself() && !imported.upload_watched);
            // Everything else is taken over.
            assert_eq!(imported.watched_folders, preferences.watched_folders);
            assert_eq!(imported.shortcuts[0].keys, preferences.shortcuts[0].keys);
        }
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn own_themes_survive_saving_and_backups() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("shotlet-own-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir)?;
        let colors = crate::ThemeColors::from_values(std::array::from_fn(|index| index as u32));
        let mut preferences = CapturePreferences::default();
        let id = CustomTheme::put(&mut preferences.themes, None, "Mine", colors)?;
        let settings = CaptureSettings::for_directory(dir.clone())?
            .with_theme(UiTheme::Custom(id))
            .with_preferences(preferences.clone());
        let (path, backup) = (dir.join("settings.json"), dir.join("backup.json"));
        settings.save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, dir.clone())?;
        loaded.export_at(&backup)?;
        let (imported, _, _) = CaptureSettings::import_with_formats(&backup, dir.clone())?;
        for restored in [&loaded, &imported] {
            assert_eq!(restored.theme, UiTheme::Custom(id));
            assert_eq!(restored.preferences.themes, preferences.themes);
        }
        // Even as many as allowed leave the file far below its limit.
        while preferences.themes.len() < CustomTheme::MAX {
            CustomTheme::put(&mut preferences.themes, None, &"ä".repeat(40), colors)?;
        }
        settings.with_preferences(preferences).save_at(&path)?;
        assert!(path.metadata()?.len() < 32 * 1024);
        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn settings_backup_round_trips_without_secrets_or_overwrites() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-settings-backup-{}",
            uuid::Uuid::new_v4()
        ));
        let current = root.join("current");
        let other = root.join("other");
        let missing = root.join("gone");
        fs::create_dir_all(&current)?;
        fs::create_dir_all(&other)?;
        let settings_path = current.join("settings.json");
        let neighbor = current.join("upload-destination.json");
        fs::write(&neighbor, b"keep-upload")?;
        let preset = RegionPreset::new(
            "Small",
            crate::PixelRegion {
                x: 1,
                y: 2,
                width: 3,
                height: 4,
            },
        )?;
        let original = CaptureSettings::for_directory(current.clone())?
            .with_theme(UiTheme::Oldschool)
            .with_hotkeys(CaptureHotkeys([
                "Ctrl+Alt+Q".into(),
                "".into(),
                "Ctrl+F9".into(),
                "".into(),
                "".into(),
                String::new(),
            ]))?
            .with_output_profile(CaptureOutputProfile::CopyOnly)
            .with_region_presets(vec![preset.clone()])?
            .with_jpeg_quality(73)?
            .with_export_format(crate::ImageExportFormat::WebP)
            .with_filename_template("Shot-{date}".into())?
            .with_capture_delay(7)?
            .with_upload_task_defaults([
                "Host".into(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ])?
            .with_output_task_profiles([
                Some(CaptureOutputProfile::SaveOnly),
                None,
                None,
                None,
                None,
                None,
            ]);
        original.save_at(&settings_path)?;
        let backup = root.join("backup.json");
        original.export_at(&backup)?;
        let exported = fs::read_to_string(&backup)?;
        assert!(!exported.contains("secret"));
        assert!(!exported.contains("credential"));
        assert!(!exported.contains("upload-destination"));
        assert!(exported.contains("Shot-{date}"));
        let (imported, kept) = CaptureSettings::import_at(&backup, current.clone())?;
        assert!(!kept);
        assert_eq!(imported.output_directory, current);
        assert_eq!(imported.theme, UiTheme::Oldschool);
        assert_eq!(imported.output_profile, CaptureOutputProfile::CopyOnly);
        assert_eq!(imported.region_presets, vec![preset]);
        assert_eq!(imported.jpeg_quality, 73);
        assert_eq!(imported.export_format, crate::ImageExportFormat::WebP);
        assert_eq!(imported.filename_template, "Shot-{date}");
        assert_eq!(imported.capture_delay_seconds, 7);
        assert_eq!(imported.hotkeys.0[0], "Ctrl+Alt+Q");
        assert_eq!(imported.upload_task_defaults[0], "Host");
        assert!(imported.upload_task_defaults[1].is_empty());
        assert_eq!(
            imported.output_task_profiles[0],
            Some(CaptureOutputProfile::SaveOnly)
        );
        assert!(imported.output_task_profiles[1].is_none());
        assert!(!imported.strip_metadata_on_upload);
        let moved = CaptureSettings::for_directory(other.clone())?
            .with_theme(UiTheme::Dark)
            .with_output_profile(CaptureOutputProfile::SaveOnly)
            .with_jpeg_quality(40)?
            .with_capture_delay(4)?;
        let other_backup = root.join("other.json");
        moved.export_at(&other_backup)?;
        let (imported, kept) = CaptureSettings::import_at(&other_backup, current.clone())?;
        assert!(!kept);
        assert_eq!(imported.output_directory, other);
        let missing_settings = CaptureSettings::for_directory(missing)?
            .with_theme(UiTheme::Oldschool)
            .with_jpeg_quality(55)?;
        let missing_backup = root.join("missing.json");
        missing_settings.export_at(&missing_backup)?;
        let (imported, kept) = CaptureSettings::import_at(&missing_backup, current.clone())?;
        assert!(kept);
        assert_eq!(imported.output_directory, current);
        assert_eq!(imported.jpeg_quality, 55);
        let existing = fs::read(&backup)?;
        assert!(original.export_at(&backup).is_err());
        assert_eq!(fs::read(&backup)?, existing);
        assert!(CaptureSettings::import_at(&neighbor, current.clone()).is_err());
        fs::write(&backup, b"{\"version\":2}")?;
        assert!(CaptureSettings::import_at(&backup, current.clone()).is_err());
        assert_eq!(fs::read(&neighbor)?, b"keep-upload");
        assert_eq!(
            CaptureSettings::load_at(&settings_path, current)?.jpeg_quality,
            73
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn upload_task_defaults_round_trip_validate_and_survive_other_saves() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-upload-task-defaults-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");
        let defaults = [
            "Host".into(),
            String::new(),
            " Annotate ".into(),
            String::new(),
            String::new(),
            "Display".into(),
        ];
        CaptureSettings::for_directory(root.clone())?
            .with_theme(UiTheme::Oldschool)
            .with_output_profile(CaptureOutputProfile::CopyOnly)
            .with_jpeg_quality(73)?
            .with_upload_task_defaults(defaults)?
            .save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert_eq!(loaded.upload_task_defaults[0], "Host");
        assert!(loaded.upload_task_defaults[1].is_empty());
        assert_eq!(loaded.upload_task_defaults[2], "Annotate");
        assert_eq!(loaded.upload_task_defaults[5], "Display");
        assert_eq!(loaded.theme, UiTheme::Oldschool);
        assert_eq!(loaded.jpeg_quality, 73);
        loaded.with_theme(UiTheme::Dark).save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert_eq!(loaded.upload_task_defaults[0], "Host");
        assert_eq!(loaded.upload_task_defaults[2], "Annotate");
        assert_eq!(loaded.theme, UiTheme::Dark);
        let before = fs::read(&path)?;
        let mut invalid = CaptureSettings::load_at(&path, root.clone())?;
        invalid.upload_task_defaults[0] = "bad\nname".into();
        assert!(invalid.save_at(&path).is_err());
        assert_eq!(fs::read(&path)?, before);
        invalid.upload_task_defaults[0] = "x".repeat(65);
        assert!(invalid.save_at(&path).is_err());
        assert_eq!(fs::read(&path)?, before);
        assert!(
            CaptureSettings::for_directory(root.clone())?
                .with_upload_task_defaults([
                    "\u{7}".into(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ])
                .is_err()
        );
        let mut stored: serde_json::Value = serde_json::from_slice(&before)?;
        stored["upload_task_defaults"][0] = "bad\nname".into();
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
        stored
            .as_object_mut()
            .unwrap()
            .remove("upload_task_defaults");
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(
            CaptureSettings::load_at(&path, root.clone())?
                .upload_task_defaults
                .iter()
                .all(String::is_empty)
        );
        fs::remove_file(path)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn output_task_profiles_round_trip_validate_and_survive_other_saves() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-output-task-profiles-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");
        let profiles = [
            Some(CaptureOutputProfile::CopyOnly),
            None,
            Some(CaptureOutputProfile::AnnotateFirst),
            None,
            None,
            Some(CaptureOutputProfile::SaveOnly),
        ];
        CaptureSettings::for_directory(root.clone())?
            .with_theme(UiTheme::Oldschool)
            .with_output_profile(CaptureOutputProfile::SaveAndCopy)
            .with_jpeg_quality(73)?
            .with_output_task_profiles(profiles)
            .save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert_eq!(
            loaded.output_task_profiles[0],
            Some(CaptureOutputProfile::CopyOnly)
        );
        assert!(loaded.output_task_profiles[1].is_none());
        assert_eq!(
            loaded.output_task_profiles[2],
            Some(CaptureOutputProfile::AnnotateFirst)
        );
        assert_eq!(
            loaded.output_task_profiles[5],
            Some(CaptureOutputProfile::SaveOnly)
        );
        assert_eq!(loaded.output_profile, CaptureOutputProfile::SaveAndCopy);
        assert_eq!(loaded.theme, UiTheme::Oldschool);
        assert_eq!(loaded.jpeg_quality, 73);
        loaded.with_theme(UiTheme::Dark).save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert_eq!(
            loaded.output_task_profiles[0],
            Some(CaptureOutputProfile::CopyOnly)
        );
        assert_eq!(
            loaded.output_task_profiles[2],
            Some(CaptureOutputProfile::AnnotateFirst)
        );
        assert_eq!(loaded.theme, UiTheme::Dark);
        assert_eq!(loaded.output_profile, CaptureOutputProfile::SaveAndCopy);
        let before = fs::read(&path)?;
        let mut stored: serde_json::Value = serde_json::from_slice(&before)?;
        stored["output_task_profiles"][0] = "upload".into();
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
        stored
            .as_object_mut()
            .unwrap()
            .remove("output_task_profiles");
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(
            CaptureSettings::load_at(&path, root.clone())?
                .output_task_profiles
                .iter()
                .all(Option::is_none)
        );
        let backup = root.join("backup.json");
        CaptureSettings::for_directory(root.clone())?
            .with_output_task_profiles(profiles)
            .export_at(&backup)?;
        let (imported, kept) = CaptureSettings::import_at(&backup, root.clone())?;
        assert!(!kept);
        assert_eq!(imported.output_task_profiles, profiles);
        fs::remove_file(path)?;
        fs::remove_file(backup)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn strip_metadata_on_upload_persists_defaults_and_survives_other_saves() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "shotlet-strip-metadata-settings-{}",
            uuid::Uuid::new_v4()
        ));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");
        CaptureSettings::for_directory(root.clone())?
            .with_theme(UiTheme::Oldschool)
            .with_jpeg_quality(73)?
            .with_strip_metadata_on_upload(true)
            .save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert!(loaded.strip_metadata_on_upload);
        assert_eq!(loaded.theme, UiTheme::Oldschool);
        assert_eq!(loaded.jpeg_quality, 73);
        loaded.with_theme(UiTheme::Dark).save_at(&path)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert!(loaded.strip_metadata_on_upload);
        assert_eq!(loaded.theme, UiTheme::Dark);
        let backup = root.join("backup.json");
        loaded
            .with_strip_metadata_on_upload(true)
            .export_at(&backup)?;
        let (imported, kept) = CaptureSettings::import_at(&backup, root.clone())?;
        assert!(!kept);
        assert!(imported.strip_metadata_on_upload);
        let sharing = CapturePreferences {
            upload_after_capture: true,
            folder_template: "{app}/{year}".into(),
            window_name_template: "{app} {counter:4}".into(),
            upload_name: UploadName::File,
            text_language: "de-DE".into(),
            shortcuts: vec![CustomShortcut {
                keys: "Ctrl+Alt+T".into(),
                output: Some(CaptureOutputProfile::CopyOnly),
                upload: true,
                format: Some(crate::ImageExportFormat::Jpeg),
                folder: root.to_str().unwrap().into(),
                style: Some(crate::ImageStyle::default()),
                ..CustomShortcut::new(ShortcutAction::Region)
            }],
            ..Default::default()
        };
        let shared = CaptureSettings::load_at(&path, root.clone())?.with_preferences(sharing.clone());
        shared.save_at(&path)?;
        assert_eq!(CaptureSettings::load_at(&path, root.clone())?.preferences, sharing);
        let sharing_backup = root.join("sharing.json");
        shared.export_at(&sharing_backup)?;
        let (imported, _) = CaptureSettings::import_at(&sharing_backup, root.clone())?;
        assert!(!imported.preferences.upload_after_capture);
        assert_eq!(imported.preferences.shortcuts[0].keys, "Ctrl+Alt+T");
        assert!(!imported.preferences.shortcuts[0].upload);
        assert_eq!(imported.preferences.folder_template, "{app}/{year}");
        fs::remove_file(sharing_backup)?;
        let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        stored["preferences"] = serde_json::json!({"month_folders": true});
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        let older = CaptureSettings::load_at(&path, root.clone())?.preferences;
        assert_eq!((older.month_folders, older.folder_template.as_str()), (false, "{year}-{month}"));
        assert!(older.copy_upload_link && !older.upload_after_capture);
        stored["preferences"] = serde_json::json!({"folder_template": "../outside"});
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
        stored["preferences"] = serde_json::json!({"text_language": "../de"});
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(CaptureSettings::load_at(&path, root.clone()).is_err());
        stored.as_object_mut().unwrap().remove("preferences");
        stored
            .as_object_mut()
            .unwrap()
            .remove("strip_metadata_on_upload");
        fs::write(&path, serde_json::to_vec(&stored)?)?;
        assert!(!CaptureSettings::load_at(&path, root.clone())?.strip_metadata_on_upload);
        fs::remove_file(path)?;
        fs::remove_file(backup)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn languages_round_trip_stay_backward_compatible_and_tolerate_unknown_values() -> Result<()> {
        let root = std::env::temp_dir().join(format!("shotlet-lang-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root)?;
        let path = root.join("settings.json");

        for language in Language::ALL {
            let prefs = CapturePreferences { language, ..Default::default() };
            CaptureSettings::for_directory(root.clone())?
                .with_preferences(prefs)
                .save_at(&path)?;
            let raw: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
            // Older versions only understand english, german, system in "language".
            let legacy = raw["preferences"]["language"].as_str().unwrap();
            assert!(matches!(legacy, "english" | "german" | "system"), "{language:?} -> {legacy}");
            let loaded = CaptureSettings::load_at(&path, root.clone())?;
            assert_eq!(loaded.preferences.language, language);
        }

        // Unknown future language values must not break settings loading.
        let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(&path)?)?;
        raw["preferences"]["language"] = serde_json::json!("klingon");
        raw["preferences"]["language_code"] = serde_json::json!("tlh");
        raw["preferences"]["copy_upload_link"] = serde_json::json!(false);
        fs::write(&path, serde_json::to_vec(&raw)?)?;
        let loaded = CaptureSettings::load_at(&path, root.clone())?;
        assert_eq!(loaded.preferences.language, Language::English);
        assert!(!loaded.preferences.copy_upload_link);

        fs::remove_file(path)?;
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn system_language_detection_maps_supported_and_excludes_traditional_chinese() {
        assert_eq!(parse_system_language("de_DE.UTF-8"), Language::German);
        assert_eq!(parse_system_language("de-AT"), Language::German);
        assert_eq!(parse_system_language("es-ES"), Language::Spanish);
        assert_eq!(parse_system_language("es-MX"), Language::Spanish);
        assert_eq!(parse_system_language("es-419"), Language::Spanish);
        assert_eq!(parse_system_language("fr-FR"), Language::French);
        assert_eq!(parse_system_language("fr_CA.UTF-8"), Language::French);
        assert_eq!(parse_system_language("pt-BR"), Language::Portuguese);
        assert_eq!(parse_system_language("pt-PT"), Language::Portuguese);
        assert_eq!(parse_system_language("hi-IN"), Language::Hindi);
        assert_eq!(parse_system_language("hi_IN.UTF-8"), Language::Hindi);
        assert_eq!(parse_system_language("zh-CN"), Language::SimplifiedChinese);
        assert_eq!(parse_system_language("zh_CN.UTF-8"), Language::SimplifiedChinese);
        assert_eq!(parse_system_language("zh-SG"), Language::SimplifiedChinese);
        assert_eq!(parse_system_language("zh-Hans"), Language::SimplifiedChinese);
        assert_eq!(parse_system_language("zh-Hans-CN"), Language::SimplifiedChinese);
        assert_eq!(parse_system_language("ru-RU"), Language::Russian);
        assert_eq!(parse_system_language("ru_RU.UTF-8"), Language::Russian);
        assert_eq!(parse_system_language("id-ID"), Language::Indonesian);
        assert_eq!(parse_system_language("in_ID"), Language::Indonesian);
        assert_eq!(parse_system_language("bn-BD"), Language::Bengali);
        assert_eq!(parse_system_language("bn_IN.UTF-8"), Language::Bengali);
        assert_eq!(parse_system_language("ja-JP"), Language::Japanese);
        assert_eq!(parse_system_language("ja_JP.UTF-8"), Language::Japanese);
        assert_eq!(parse_system_language("ko-KR"), Language::Korean);
        assert_eq!(parse_system_language("ko_KR.UTF-8"), Language::Korean);
        // Traditional Chinese must fall back to English.
        assert_eq!(parse_system_language("zh-TW"), Language::English);
        assert_eq!(parse_system_language("zh_TW.UTF-8"), Language::English);
        assert_eq!(parse_system_language("zh-HK"), Language::English);
        assert_eq!(parse_system_language("zh-MO"), Language::English);
        assert_eq!(parse_system_language("zh-Hant"), Language::English);
        assert_eq!(parse_system_language("zh-Hant-TW"), Language::English);
        assert_eq!(parse_system_language("zh"), Language::English);
        assert_eq!(parse_system_language("it-IT"), Language::English);
        assert_eq!(parse_system_language("C"), Language::English);
        assert_eq!(parse_system_language(""), Language::English);

        // Windows LANGID mapping.
        assert_eq!(language_from_windows_id(0x0407), Language::German);
        assert_eq!(language_from_windows_id(0x0c0a), Language::Spanish);
        assert_eq!(language_from_windows_id(0x080a), Language::Spanish);
        assert_eq!(language_from_windows_id(0x040c), Language::French);
        assert_eq!(language_from_windows_id(0x0c0c), Language::French);
        assert_eq!(language_from_windows_id(0x0416), Language::Portuguese);
        assert_eq!(language_from_windows_id(0x0816), Language::Portuguese);
        assert_eq!(language_from_windows_id(0x0439), Language::Hindi);
        assert_eq!(language_from_windows_id(0x0419), Language::Russian);
        assert_eq!(language_from_windows_id(0x0421), Language::Indonesian);
        assert_eq!(language_from_windows_id(0x0445), Language::Bengali);
        assert_eq!(language_from_windows_id(0x0845), Language::Bengali);
        assert_eq!(language_from_windows_id(0x0411), Language::Japanese);
        assert_eq!(language_from_windows_id(0x0412), Language::Korean);
        assert_eq!(language_from_windows_id(0x0804), Language::SimplifiedChinese);
        assert_eq!(language_from_windows_id(0x1004), Language::SimplifiedChinese);
        assert_eq!(language_from_windows_id(0x7804), Language::SimplifiedChinese);
        assert_eq!(language_from_windows_id(0x0404), Language::English); // zh-TW
        assert_eq!(language_from_windows_id(0x0c04), Language::English); // zh-HK
        assert_eq!(language_from_windows_id(0x1404), Language::English); // zh-MO
        assert_eq!(language_from_windows_id(0x7c04), Language::English); // zh-Hant
        assert_eq!(language_from_windows_id(0x0409), Language::English); // en-US
    }
}
