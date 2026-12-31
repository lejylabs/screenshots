//! What happens once a screenshot is copied and saved: steps the user combines freely.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What the clipboard holds in the end. Only one of them fits, so this is a choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureClipboard {
    /// The picture, if the output copies it at all.
    #[default]
    Picture,
    Text,
    Code,
    File,
    Path,
}

impl CaptureClipboard {
    /// Copying a file itself is offered on Windows only.
    #[cfg(target_os = "windows")]
    pub const ALL: &'static [Self] = &[
        Self::Picture,
        Self::Text,
        Self::Code,
        Self::File,
        Self::Path,
    ];
    #[cfg(not(target_os = "windows"))]
    pub const ALL: &'static [Self] = &[Self::Picture, Self::Text, Self::Code, Self::Path];

    pub fn label(self) -> &'static str {
        match self {
            Self::Picture => "The picture",
            Self::Text => "Text in the picture",
            Self::Code => "QR code content",
            Self::File => "The saved file",
            Self::Path => "The file path",
        }
    }

    /// Text and codes are read from the pixels; the others name the saved file.
    pub fn needs_file(self) -> bool {
        matches!(self, Self::File | Self::Path)
    }
}

/// A program that receives the saved screenshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureProgram {
    pub path: String,
    /// `{file}` stands for the screenshot; without it the file comes last.
    #[serde(default)]
    pub arguments: String,
    /// Starts after every screenshot instead of only being offered.
    #[serde(default)]
    pub automatic: bool,
}

impl CaptureProgram {
    pub const MAX: usize = 8;

    pub fn name(&self) -> String {
        Path::new(&self.path).file_stem().map_or_else(
            || self.path.clone(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.path.len() <= 4096
                && !self.path.chars().any(char::is_control)
                && Path::new(&self.path).is_absolute(),
            "Choose the program file itself"
        );
        ensure!(
            self.arguments.len() <= 1024 && !self.arguments.chars().any(char::is_control),
            "The arguments are too long"
        );
        ensure!(
            self.arguments.matches('"').count().is_multiple_of(2),
            "A quotation mark is missing"
        );
        Ok(())
    }

    /// Spaces separate arguments, quotation marks keep them together. The file name is put in
    /// afterwards, so nothing in it can become another argument.
    fn arguments_for(&self, file: &str) -> Vec<String> {
        let (mut found, mut current) = (Vec::new(), None::<String>);
        let mut quoted = false;
        for letter in self.arguments.chars() {
            match letter {
                '"' => {
                    quoted = !quoted;
                    current.get_or_insert_default();
                }
                ' ' if !quoted => found.extend(current.take()),
                _ => current.get_or_insert_default().push(letter),
            }
        }
        found.extend(current);
        if !found.iter().any(|argument| argument.contains("{file}")) {
            found.push("{file}".into());
        }
        found
            .iter()
            .map(|argument| argument.replace("{file}", file))
            .collect()
    }

    /// Starts the program itself, without a shell, and does not wait for it.
    pub fn start(&self, file: &Path) -> Result<()> {
        self.validate()?;
        let file = file.to_str().context("The file name cannot be passed on")?;
        let child = std::process::Command::new(&self.path)
            .args(self.arguments_for(file))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .context("The program could not be started")?;
        #[cfg(unix)]
        std::thread::Builder::new()
            .name("capture-program".into())
            .stack_size(64 * 1024)
            .spawn(move || {
                // Otherwise the ended program stays in the process list.
                let mut child = child;
                let _ = child.wait();
            })?;
        #[cfg(not(unix))]
        drop(child);
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AfterCapture {
    /// Shows a menu with everything that can be done with the screenshot.
    pub ask: bool,
    pub pin: bool,
    pub reveal: bool,
    pub clipboard: CaptureClipboard,
    pub programs: Vec<CaptureProgram>,
}

impl AfterCapture {
    pub(crate) fn validated(mut self) -> Result<Self> {
        ensure!(
            self.programs.len() <= CaptureProgram::MAX,
            "At most 8 programs can be added"
        );
        for program in &mut self.programs {
            program.path = program.path.trim().to_owned();
            program.arguments = program.arguments.trim().to_owned();
            program.validate()?;
        }
        Ok(self)
    }

    /// Paths of another system mean nothing here and must not refuse the whole backup.
    pub(crate) fn drop_foreign_programs(&mut self) {
        self.programs.retain(|program| Path::new(program.path.trim()).is_absolute());
    }

    /// A settings file from elsewhere never starts programs on its own.
    pub(crate) fn stop_programs(&mut self) {
        for program in &mut self.programs {
            program.automatic = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(arguments: &str) -> CaptureProgram {
        CaptureProgram {
            path: std::env::current_exe().unwrap().to_str().unwrap().into(),
            arguments: arguments.into(),
            automatic: true,
        }
    }

    #[test]
    fn the_file_stays_one_argument_and_comes_last_without_a_place() {
        let file = r#"C:\my shots\a "b" {file}.png"#;
        for (arguments, expected) in [
            ("", vec![file.to_owned()]),
            ("  -x  ", vec!["-x".into(), file.into()]),
            (
                r#"--in="{file}" "a b" """#,
                vec![format!("--in={file}"), "a b".into(), String::new()],
            ),
        ] {
            assert_eq!(
                program(arguments).arguments_for(file),
                expected,
                "{arguments}"
            );
        }
    }

    #[test]
    fn programs_are_checked_and_do_not_start_from_a_backup() {
        let steps = |programs| {
            AfterCapture {
                programs,
                ..Default::default()
            }
            .validated()
        };
        let mut kept = steps(vec![program(" -x ")]).unwrap();
        assert_eq!(kept.programs[0].arguments, "-x");
        kept.stop_programs();
        assert!(!kept.programs[0].automatic);
        kept.programs.push(CaptureProgram { path: "elsewhere/tool".into(), ..program("") });
        kept.drop_foreign_programs();
        assert!(kept.programs.len() == 1 && kept.validated().is_ok());
        assert!(steps(vec![program("\"a")]).is_err());
        assert!(
            steps(vec![CaptureProgram {
                path: "notepad.exe".into(),
                ..program("")
            }])
            .is_err()
        );
        assert!(steps(vec![program(""); CaptureProgram::MAX + 1]).is_err());
    }
}
