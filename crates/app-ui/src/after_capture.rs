//! The steps after a screenshot that the user combined, and the menu that offers them all.
use super::*;
use app_core::CaptureClipboard;

/// The screenshot the steps work with: its file, once it is saved, and the pixels that are in
/// memory anyway.
#[derive(Clone)]
pub(super) struct Finished {
    pub(super) file: Option<PathBuf>,
    pub(super) pixels: Option<Arc<image::RgbaImage>>,
}

#[cfg(target_os = "windows")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Edit,
    Pin,
    Upload,
    Clipboard(CaptureClipboard),
    Reveal,
    Program(usize),
}

impl CaptureWorkspace {
    /// `newest`: no later capture is waiting that owns the clipboard and what is on the screen.
    pub(super) fn run_after_capture(
        &mut self,
        image: Finished,
        newest: bool,
        uploads: bool,
        cx: &mut Context<Self>,
    ) {
        let steps = self.preferences.after_capture.clone();
        if steps.pin {
            self.pin_finished(&image, cx);
        }
        for program in steps.programs.iter().filter(|program| program.automatic) {
            self.start_capture_program(program.clone(), &image, cx);
        }
        if newest {
            if steps.reveal
                && let Some(file) = &image.file
            {
                cx.reveal_path(file);
            }
            if steps.clipboard != CaptureClipboard::Picture {
                self.copy_from_capture(steps.clipboard, &image, cx);
            }
            #[cfg(target_os = "windows")]
            if steps.ask {
                self.ask_after_capture(image, uploads, cx);
            }
        }
        #[cfg(not(target_os = "windows"))]
        let _ = uploads;
    }

    fn pin_finished(&mut self, image: &Finished, cx: &mut Context<Self>) {
        if let Some(pixels) = image.pixels.clone() {
            self.pin_pixels(pixels, cx);
        } else if let Some(file) = image.file.clone() {
            self.pin_file(file, cx);
        }
    }

    fn copy_from_capture(
        &mut self,
        what: CaptureClipboard,
        image: &Finished,
        cx: &mut Context<Self>,
    ) {
        match what {
            CaptureClipboard::Picture => {}
            CaptureClipboard::Text | CaptureClipboard::Code => {
                let tool = if what == CaptureClipboard::Text {
                    tools::ScreenTool::Text
                } else {
                    tools::ScreenTool::Qr
                };
                if let Some(pixels) = image.pixels.clone() {
                    self.read_pixels(tool, pixels, cx);
                } else if let Some(file) = image.file.clone() {
                    self.run_image_tool(tool, file, cx);
                }
            }
            CaptureClipboard::File | CaptureClipboard::Path => {
                let Some(file) = image.file.clone() else {
                    self.step_failed("Not copied", "The screenshot was not saved".into(), cx);
                    return;
                };
                #[cfg(target_os = "windows")]
                if what == CaptureClipboard::File {
                    self.start_file_copy(file, None, FileClipboardKind::File, cx);
                    return;
                }
                self.start_file_copy(file, None, FileClipboardKind::Path, cx);
            }
        }
    }

    fn start_capture_program(
        &mut self,
        program: app_core::CaptureProgram,
        image: &Finished,
        cx: &mut Context<Self>,
    ) {
        let Some(file) = image.file.clone() else {
            self.step_failed(
                "Program not started",
                "The screenshot was not saved".into(),
                cx,
            );
            return;
        };
        cx.spawn(async move |this, cx| {
            let name = program.name();
            let started = cx
                .background_spawn(async move { program.start(&file) })
                .await;
            if let Err(error) = started {
                this.update(cx, |this, cx| {
                    this.step_failed("Program not started", format!("{name}: {error:#}"), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    fn step_failed(&mut self, title: &'static str, error: String, cx: &mut Context<Self>) {
        tracing::warn!(title, "a step after the capture failed");
        self.capture_status = format!("{title}: {error}");
        if self.control.is_none() {
            tools::notify(title, error.clone(), cx);
        }
        self.show_notification(
            crate::ui::Notification::error(tr(error)).title(tr(title)),
            cx,
        );
        cx.notify();
    }

    /// Everything that can be done with this screenshot; `None` draws a line.
    #[cfg(target_os = "windows")]
    fn steps_for(&self, image: &Finished, uploads: bool) -> Vec<Option<(Step, String)>> {
        let mut steps = Vec::new();
        let mut add = |step, label: &str| steps.push(Some((step, language::tr_text(label))));
        add(Step::Edit, "Edit");
        add(Step::Pin, "Pin to the screen");
        if self.upload_destination.is_some() && !uploads {
            add(Step::Upload, "Upload");
        }
        if tools::installed() {
            add(
                Step::Clipboard(CaptureClipboard::Text),
                "Copy text from the picture",
            );
            add(
                Step::Clipboard(CaptureClipboard::Code),
                "Copy the QR code content",
            );
        }
        if image.file.is_some() {
            add(Step::Clipboard(CaptureClipboard::File), "Copy the file");
            add(
                Step::Clipboard(CaptureClipboard::Path),
                "Copy the file path",
            );
            add(Step::Reveal, "Show in folder");
            let programs = &self.preferences.after_capture.programs;
            if !programs.is_empty() {
                steps.push(None);
                steps.extend(programs.iter().enumerate().map(|(index, program)| {
                    let label = language::tr_text(&format!("Open with {}", program.name()));
                    Some((Step::Program(index), label))
                }));
            }
        }
        steps
    }

    #[cfg(target_os = "windows")]
    fn ask_after_capture(&mut self, image: Finished, uploads: bool, cx: &mut Context<Self>) {
        // Tests must not open a menu on the desktop.
        if cfg!(test) || self.capturing || self.preview_active || self.editor.is_some() {
            return;
        }
        let steps = self.steps_for(&image, uploads);
        let labels: Vec<_> = steps
            .iter()
            .map(|step| step.as_ref().map(|(_, label)| label.clone()))
            .collect();
        let dark = theme::current(cx).is_dark();
        cx.spawn(async move |this, cx| {
            let chosen = cx
                .background_spawn(async move { app_core::pick_from_menu(&labels, dark) })
                .await;
            let step = chosen.and_then(|index| steps.get(index)?.as_ref().map(|(step, _)| *step));
            if let Some(step) = step {
                this.update(cx, |this, cx| this.run_step(step, image, cx))
                    .ok();
            }
        })
        .detach();
    }

    #[cfg(target_os = "windows")]
    fn run_step(&mut self, step: Step, image: Finished, cx: &mut Context<Self>) {
        if self.quitting {
            return;
        }
        match step {
            Step::Edit => {
                // Without a saved file the latest screenshot is still in memory.
                if let Some(file) = image.file {
                    self.open_history_editor(file, cx);
                } else if self.is_latest(&image) {
                    self.open_redaction_editor(cx);
                }
            }
            Step::Pin => self.pin_finished(&image, cx),
            Step::Upload => {
                let source = match image.file {
                    Some(file) => output_queue::FollowUpSource::File(file),
                    None => match self.last_capture.clone().filter(|_| self.is_latest(&image)) {
                        Some(shot) => output_queue::FollowUpSource::Pixels(Box::new(shot)),
                        None => return,
                    },
                };
                if let Some(destination) = self.upload_destination.clone() {
                    self.queue_upload(source, destination, false, cx);
                }
            }
            Step::Clipboard(what) => self.copy_from_capture(what, &image, cx),
            Step::Reveal => {
                if let Some(file) = &image.file {
                    cx.reveal_path(file);
                }
            }
            Step::Program(index) => {
                if let Some(program) = self.preferences.after_capture.programs.get(index).cloned() {
                    self.start_capture_program(program, &image, cx);
                }
            }
        }
        cx.notify();
    }

    #[cfg(target_os = "windows")]
    fn is_latest(&self, image: &Finished) -> bool {
        self.last_capture
            .as_ref()
            .zip(image.pixels.as_ref())
            .is_some_and(|(latest, pixels)| Arc::ptr_eq(&latest.pixels, pixels))
    }

    /// Adds a program; it is only offered until the user lets it start on its own.
    pub(super) fn add_capture_program(&mut self, cx: &mut Context<Self>) {
        if self.settings_loading || self.settings_saving || self.quitting {
            return;
        }
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Choose a program")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            this.update(cx, |this, cx| {
                match paths.first().and_then(|path| path.to_str()) {
                    Some(path) => {
                        let path = path.to_owned();
                        this.change_preferences(
                            |preferences| {
                                preferences
                                    .after_capture
                                    .programs
                                    .push(app_core::CaptureProgram {
                                        path,
                                        arguments: String::new(),
                                        automatic: false,
                                    })
                            },
                            cx,
                        );
                    }
                    None => this.settings_status = "This file name cannot be stored".into(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[gpui::test]
    fn the_menu_offers_what_is_possible_and_the_steps_follow_it(cx: &mut gpui::TestAppContext) {
        let handle = ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                let program = app_core::CaptureProgram {
                    path: "C:/missing/tool.exe".into(),
                    arguments: String::new(),
                    automatic: true,
                };
                this.preferences.after_capture.programs = vec![program];
                this.preferences.after_capture.pin = true;
                this.upload_destination = None;
                let pixels = Some(Arc::new(image::RgbaImage::new(20, 10)));
                let copied = Finished {
                    file: None,
                    pixels: pixels.clone(),
                };
                let steps = |this: &CaptureWorkspace, image: &Finished| -> Vec<Option<Step>> {
                    let found = this.steps_for(image, false);
                    found
                        .into_iter()
                        .map(|step| step.map(|(step, _)| step))
                        .collect()
                };
                assert_eq!(steps(this, &copied), [Some(Step::Edit), Some(Step::Pin)]);
                let saved = Finished {
                    file: Some("C:/missing/a.png".into()),
                    pixels,
                };
                assert_eq!(steps(this, &saved).last(), Some(&Some(Step::Program(0))));

                this.run_after_capture(copied, true, false, cx);
                assert!(this.pins.active());
                assert!(this.capture_status.contains("was not saved"));
                this.run_after_capture(saved, true, false, cx);
            })
            .unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, _| {
                assert!(this.capture_status.starts_with("Program not started: tool"));
            })
            .unwrap();
    }
}
