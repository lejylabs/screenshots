//! The names of the appearances, and color themes made by users.
//!
//! A theme file holds a name and colors, nothing else:
//! `{"version": 1, "name": "My theme", "colors": {"background": "#1e1e2e", …}}`.
//! Only `background`, `text` and `accent` are required.
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};

macro_rules! ui_themes {
    ($($variant:ident $key:literal $label:literal,)*) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub enum UiTheme {
            /// Also what a missing, retired or unknown name means.
            #[default]
            $($variant,)*
            /// The [`CustomTheme`] with this number.
            Custom(u32),
        }

        impl UiTheme {
            pub const BUILT_IN: &'static [Self] = &[$(Self::$variant,)*];

            /// Saved name and shown name; nothing for a theme of the user.
            const fn names(self) -> Option<(&'static str, &'static str)> {
                match self {
                    $(Self::$variant => Some(($key, $label)),)*
                    Self::Custom(_) => None,
                }
            }
        }
    };
}

ui_themes! {
    Classic "classic" "Classic",
    Shotlet "shotlet" "Shotlet",
    // Saved as "default" since it was the default once, so whoever uses it keeps it.
    Dark "default" "Dark",
    Oldschool "oldschool" "Oldschool",
    AyuDark "ayu_dark" "Ayu Dark",
    AyuMirage "ayu_mirage" "Ayu Mirage",
    CatppuccinMocha "catppuccin_mocha" "Catppuccin Mocha",
    Cobalt "cobalt" "Cobalt",
    Dracula "dracula" "Dracula",
    GitHubDark "github_dark" "GitHub Dark",
    GruvboxDark "gruvbox_dark" "Gruvbox Dark",
    Monokai "monokai" "Monokai",
    Nord "nord" "Nord",
    SolarizedDark "solarized_dark" "Solarized Dark",
    TokyoNight "tokyo_night" "Tokyo Night",
    AyuLight "ayu_light" "Ayu Light",
    CatppuccinLatte "catppuccin_latte" "Catppuccin Latte",
    GitHubLight "github_light" "GitHub Light",
    GruvboxLight "gruvbox_light" "Gruvbox Light",
    OneLight "one_light" "One Light",
    SolarizedLight "solarized_light" "Solarized Light",
}

const CUSTOM: &str = "custom_";

impl UiTheme {
    /// Nothing for a theme of the user, which has its own name.
    pub fn label(self) -> Option<&'static str> {
        self.names().map(|(_, label)| label)
    }
}

impl Serialize for UiTheme {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match (self.names(), self) {
            (Some((key, _)), _) => serializer.serialize_str(key),
            (None, Self::Custom(id)) => serializer.collect_str(&format_args!("{CUSTOM}{id}")),
            (None, _) => unreachable!("built-in themes have a name"),
        }
    }
}

impl<'de> Deserialize<'de> for UiTheme {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let saved = String::deserialize(deserializer)?;
        if let Some(id) = saved.strip_prefix(CUSTOM).and_then(|id| id.parse().ok()) {
            return Ok(Self::Custom(id));
        }
        Ok(Self::BUILT_IN
            .iter()
            .copied()
            .find(|theme| theme.names().is_some_and(|(key, _)| key == saved))
            .unwrap_or_default())
    }
}

/// Mixes two `0xRRGGBB` colors; `amount` is the share of the second one.
pub fn mix_colors(a: u32, b: u32, amount: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |color, shift| {
        let [a, b] = [a, b].map(|color| ((color >> shift) & 0xff) as f32);
        color | (((a + (b - a) * amount).round() as u32) << shift)
    })
}

/// Reads `#RRGGBB`, `RRGGBB` or `#RGB`.
pub fn parse_color(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some(value),
        3 => Some([8, 4, 0].into_iter().fold(0, |color, shift| {
            (color << 8) | (((value >> shift) & 0xf) * 0x11)
        })),
        _ => None,
    }
}

pub fn format_color(color: u32) -> String {
    format!("#{color:06x}")
}

/// The colors a theme chooses, as `0xRRGGBB`. The app derives all others from them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThemeColors {
    pub background: u32,
    /// Side bar, menus and dialogs.
    pub surface: u32,
    /// Title and status bar.
    pub title_bar: u32,
    pub border: u32,
    pub text: u32,
    /// Explanations and other quieter text.
    pub muted: u32,
    pub accent: u32,
    pub selection: u32,
    pub danger: u32,
    pub warning: u32,
    pub success: u32,
}

impl ThemeColors {
    pub const LEN: usize = 11;
    /// Names in theme files, in the order of [`Self::values`].
    pub const KEYS: [&'static str; Self::LEN] = [
        "background", "surface", "title_bar", "border", "text", "muted", "accent", "selection",
        "danger", "warning", "success",
    ];
    pub const LABELS: [&'static str; Self::LEN] = [
        "Background", "Panels", "Title bar", "Lines", "Text", "Quiet text", "Accent", "Selection",
        "Error", "Warning", "Success",
    ];

    pub fn values(&self) -> [u32; Self::LEN] {
        [
            self.background, self.surface, self.title_bar, self.border, self.text, self.muted,
            self.accent, self.selection, self.danger, self.warning, self.success,
        ]
    }

    pub const fn from_values(values: [u32; Self::LEN]) -> Self {
        let [
            background, surface, title_bar, border, text, muted, accent, selection, danger,
            warning, success,
        ] = values;
        Self {
            background, surface, title_bar, border, text, muted, accent, selection, danger,
            warning, success,
        }
    }
}

impl Serialize for ThemeColors {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(Self::KEYS.into_iter().zip(self.values().map(format_color)))
    }
}

impl<'de> Deserialize<'de> for ThemeColors {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let given = std::collections::BTreeMap::<String, String>::deserialize(deserializer)?;
        let mut found = [None; Self::LEN];
        for (key, value) in &given {
            let index = Self::KEYS
                .iter()
                .position(|known| known == key)
                .ok_or_else(|| D::Error::custom(format_args!("Unknown color: {key}")))?;
            found[index] = Some(parse_color(value).ok_or_else(|| {
                D::Error::custom(format_args!("{key} is not a color like #1e1e2e"))
            })?);
        }
        let need = |index: usize| {
            found[index].ok_or_else(|| {
                D::Error::custom(format_args!("The color {} is missing", Self::KEYS[index]))
            })
        };
        let (background, text, accent) = (need(0)?, need(4)?, need(6)?);
        let surface = found[1].unwrap_or_else(|| mix_colors(background, text, 0.05));
        Ok(Self {
            background,
            surface,
            title_bar: found[2].unwrap_or(surface),
            border: found[3].unwrap_or_else(|| mix_colors(background, text, 0.2)),
            text,
            muted: found[5].unwrap_or_else(|| mix_colors(text, background, 0.3)),
            accent,
            selection: found[7].unwrap_or_else(|| mix_colors(background, accent, 0.25)),
            danger: found[8].unwrap_or(0xe5534b),
            warning: found[9].unwrap_or(0xd9a03f),
            success: found[10].unwrap_or(0x57ab5a),
        })
    }
}

/// A theme of the user, kept in the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    /// Stays the same when the theme gets another name.
    pub id: u32,
    pub name: String,
    pub colors: ThemeColors,
}

#[derive(Serialize, Deserialize)]
struct ThemeFile {
    #[serde(default = "first_version")]
    version: u32,
    name: String,
    colors: ThemeColors,
}

fn first_version() -> u32 {
    1
}

impl CustomTheme {
    pub const MAX: usize = 32;
    pub const NAME_CHARS: usize = 40;
    const FILE_BYTES: u64 = 16 * 1024;

    fn checked_name(name: &str) -> Result<String> {
        let name = name.trim();
        ensure!(
            !name.is_empty()
                && name.chars().count() <= Self::NAME_CHARS
                && !name.chars().any(char::is_control),
            "Give the theme a name of at most 40 characters"
        );
        Ok(name.to_owned())
    }

    pub(crate) fn validated(themes: Vec<Self>) -> Result<Vec<Self>> {
        ensure!(themes.len() <= Self::MAX, "At most 32 own themes can be saved");
        for (index, theme) in themes.iter().enumerate() {
            Self::checked_name(&theme.name)?;
            ensure!(
                themes[..index].iter().all(|other| other.id != theme.id),
                "Two themes have the same number"
            );
        }
        Ok(themes)
    }

    /// Adds a theme, or replaces the one with the number `id`. Returns its number.
    /// A name that is taken gets a number behind it, so both stay distinguishable.
    pub fn put(
        themes: &mut Vec<Self>,
        id: Option<u32>,
        name: &str,
        colors: ThemeColors,
    ) -> Result<u32> {
        let name = Self::checked_name(name)?;
        let position = id.and_then(|id| themes.iter().position(|theme| theme.id == id));
        ensure!(
            position.is_some() || themes.len() < Self::MAX,
            "At most 32 own themes can be saved"
        );
        let id = match position {
            Some(position) => themes[position].id,
            None => (1..).find(|id| themes.iter().all(|theme| theme.id != *id)).unwrap_or(1),
        };
        let taken = |name: &str| {
            themes.iter().any(|theme| theme.id != id && theme.name == name)
                || UiTheme::BUILT_IN.iter().any(|theme| theme.label() == Some(name))
        };
        let name = if taken(&name) {
            (2..)
                .map(|number| {
                    let end = format!(" {number}");
                    let start: String = name.chars().take(Self::NAME_CHARS - end.len()).collect();
                    format!("{}{end}", start.trim_end())
                })
                .find(|name| !taken(name))
                .unwrap_or(name)
        } else {
            name
        };
        let theme = Self { id, name, colors };
        match position {
            Some(position) => themes[position] = theme,
            None => themes.push(theme),
        }
        Ok(id)
    }

    /// Reads a shared theme file: its name and colors.
    pub fn read_file(path: &Path) -> Result<(String, ThemeColors)> {
        ensure!(path.metadata()?.is_file(), "The theme must be a regular file");
        let mut bytes = Vec::new();
        fs::File::open(path)?.take(Self::FILE_BYTES + 1).read_to_end(&mut bytes)?;
        ensure!(bytes.len() as u64 <= Self::FILE_BYTES, "The theme file is too large");
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        let file: ThemeFile =
            serde_json::from_slice(bytes).context("This is not a theme for Shotlet")?;
        ensure!(file.version == 1, "This theme needs a newer version of Shotlet");
        Ok((Self::checked_name(&file.name)?, file.colors))
    }

    /// Writes a theme file to share. Never overwrites.
    pub fn write_file(path: &Path, name: &str, colors: ThemeColors) -> Result<()> {
        let file = ThemeFile { version: 1, name: Self::checked_name(name)?, colors };
        let mut bytes = serde_json::to_vec_pretty(&file)?;
        bytes.push(b'\n');
        let mut output = match fs::OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => bail!(
                "The file already exists. Choose a new name; existing files are never overwritten."
            ),
            Err(error) => return Err(error.into()),
        };
        let result = output.write_all(&bytes).and_then(|()| output.sync_all());
        if result.is_err() {
            drop(output);
            let _ = fs::remove_file(path);
        }
        Ok(result?)
    }

    /// A file name for `name` that every system accepts.
    pub fn file_name(name: &str) -> String {
        let words: Vec<_> =
            name.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
        let stem = words.join("-").to_lowercase();
        format!("{}.theme.json", if stem.is_empty() { "shotlet" } else { &stem })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: ThemeColors = ThemeColors::from_values([
        0x101112, 0x202122, 0x303132, 0x404142, 0xf0f1f2, 0xc0c1c2, 0x3366ff, 0x223355, 0xff0000,
        0xffff00, 0x00ff00,
    ]);

    #[test]
    fn saved_names_are_unique_and_unknown_ones_mean_classic() {
        let mut keys = std::collections::HashSet::new();
        for theme in UiTheme::BUILT_IN.iter().copied().chain([UiTheme::Custom(7)]) {
            let saved = serde_json::to_string(&theme).unwrap();
            assert!(keys.insert(saved.clone()));
            assert_eq!(serde_json::from_str::<UiTheme>(&saved).unwrap(), theme);
        }
        for unknown in ["\"zed\"", "\"custom_\"", "\"custom_x\""] {
            assert_eq!(serde_json::from_str::<UiTheme>(unknown).unwrap(), UiTheme::Classic);
        }
    }

    #[test]
    fn colors_are_read_as_people_write_them() {
        assert_eq!(parse_color(" #1E1e2e "), Some(0x1e1e2e));
        assert_eq!(parse_color("1e1e2e"), Some(0x1e1e2e));
        assert_eq!(parse_color("#fa0"), Some(0xffaa00));
        for wrong in ["", "#", "#12345", "+12345", "#1234567", "red", "ä1"] {
            assert_eq!(parse_color(wrong), None, "{wrong}");
        }
        assert_eq!(mix_colors(0x000000, 0xffffff, 0.5), 0x808080);
        assert_eq!(mix_colors(0x123456, 0xffffff, 0.), 0x123456);
    }

    #[test]
    fn theme_files_round_trip_and_explain_what_is_wrong() {
        let dir = std::env::temp_dir().join(format!("shotlet-theme-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(CustomTheme::file_name("Mein Thema: /Äpfel\\"));
        assert!(path.ends_with("mein-thema-äpfel.theme.json"));
        CustomTheme::write_file(&path, "Mein Thema", COLORS).unwrap();
        assert_eq!(CustomTheme::read_file(&path).unwrap(), ("Mein Thema".into(), COLORS));
        assert!(CustomTheme::write_file(&path, "Other", COLORS).is_err());
        assert_eq!(CustomTheme::read_file(&path).unwrap().0, "Mein Thema");

        let read = |text: &str| {
            fs::write(&path, text).unwrap();
            CustomTheme::read_file(&path).map_err(|error| format!("{error:#}"))
        };
        let short = r##"{"name":"Short","colors":{"background":"#000","text":"#fff","accent":"#08f"}}"##;
        let (name, colors) = read(&format!("\u{feff}{short}")).unwrap();
        assert_eq!((name.as_str(), colors.accent), ("Short", 0x0088ff));
        for (text, reason) in [
            (short.replace("accent", "acent"), "Unknown color: acent"),
            (short.replace("#08f", "blue"), "accent is not a color"),
            (short.replace(r##","accent":"#08f""##, ""), "accent is missing"),
            (short.replace("Short", " "), "Give the theme a name"),
            (short.replace(r#"{"name""#, r#"{"version":2,"name""#), "newer version"),
            ("[]".into(), "not a theme"),
            (" ".repeat(20_000), "too large"),
        ] {
            let error = read(&text).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn own_themes_keep_their_number_and_get_distinct_names() {
        let mut themes = Vec::new();
        let first = CustomTheme::put(&mut themes, None, " Mine ", COLORS).unwrap();
        let second = CustomTheme::put(&mut themes, None, "Mine", COLORS).unwrap();
        let nord = CustomTheme::put(&mut themes, None, "Nord", COLORS).unwrap();
        let names: Vec<_> = themes.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Mine", "Mine 2", "Nord 2"]);
        assert_eq!(CustomTheme::put(&mut themes, Some(second), "Mine 2", COLORS).unwrap(), second);
        assert_eq!(themes[1].name, "Mine 2");
        let long = "x".repeat(CustomTheme::NAME_CHARS);
        for _ in 0..2 {
            CustomTheme::put(&mut themes, None, &long, COLORS).unwrap();
        }
        assert_eq!(themes.last().unwrap().name.chars().count(), CustomTheme::NAME_CHARS);
        assert!(CustomTheme::put(&mut themes, None, "a\nb", COLORS).is_err());
        assert!(first != second && second != nord);
        while themes.len() < CustomTheme::MAX {
            CustomTheme::put(&mut themes, None, "More", COLORS).unwrap();
        }
        assert!(CustomTheme::put(&mut themes, None, "More", COLORS).is_err());
        assert!(CustomTheme::validated(themes.clone()).is_ok());
        themes[1].id = first;
        assert!(CustomTheme::validated(themes).is_err());
    }
}
