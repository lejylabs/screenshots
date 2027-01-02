//! Takes new pictures of watched folders into the library and uploads them when the user wants.
use super::*;
use app_core::{FolderEvent, FolderWatch};
use std::collections::VecDeque;

/// Files waiting for their upload; more would mostly be an accident.
const MOST_UPLOADS: usize = 100;

#[derive(Default)]
pub(super) struct WatchedFolders {
    /// The folders the running watch was started with.
    folders: Vec<PathBuf>,
    watch: Option<FolderWatch>,
    uploads: VecDeque<PathBuf>,
    pub(super) problems: Vec<(PathBuf, String)>,
}

impl CaptureWorkspace {
    /// Starts, changes or ends the watch so that it fits the settings.
    pub(super) fn update_folder_watch(&mut self, cx: &mut Context<Self>) {
        let own = self.output_directory.clone();
        let folders: Vec<PathBuf> = self
            .preferences
            .watched_folders
            .iter()
            .map(PathBuf::from)
            // Own screenshots are in the library already and must not be uploaded a second time.
            .filter(|folder| !own.as_ref().is_some_and(|own| folder.starts_with(own)))
            .collect();
        if !self.preferences.upload_watched {
            self.watched.uploads.clear();
        }
        if self.quitting || folders == self.watched.folders {
            return;
        }
        self.watched = WatchedFolders { folders: folders.clone(), ..Default::default() };
        if folders.is_empty() {
            return;
        }
        let (watch, mut events) = match FolderWatch::start(folders.clone()) {
            Ok(started) => started,
            Err(error) => {
                self.settings_status = format!("Folders are not watched: {error}");
                return;
            }
        };
        self.watched.watch = Some(watch);
        // Ends with its watch, because that closes the channel.
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let taken = this.update(cx, |this, cx| {
                    if this.watched.folders != folders || this.quitting {
                        return false;
                    }
                    this.folder_event(event, cx);
                    true
                });
                if !taken.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    fn folder_event(&mut self, event: FolderEvent, cx: &mut Context<Self>) {
        match event {
            FolderEvent::New(paths) => self.take_watched_files(paths, cx),
            FolderEvent::Failed(folder, error) => {
                self.settings_status = format!("{} is not watched: {error}", folder.display());
                self.watched.problems.push((folder, error));
            }
            FolderEvent::Missed => {
                self.capture_status =
                    "Many new files at once · Some from a watched folder were left out".into();
            }
        }
        cx.notify();
    }

    fn take_watched_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if self.preferences.upload_watched && self.upload_destination.is_some() {
            let room = MOST_UPLOADS.saturating_sub(self.watched.uploads.len());
            if paths.len() > room {
                self.upload_status = "Too many new files · Some were not uploaded".into();
            }
            self.watched.uploads.extend(paths.iter().take(room).cloned());
            self.upload_next_watched(cx);
        }
        let images: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| {
                !path.extension().is_some_and(|kind| {
                    kind.eq_ignore_ascii_case("mp4") || kind.eq_ignore_ascii_case("gif")
                })
            })
            .collect();
        let Some(database) = self.history_database.clone().filter(|_| !images.is_empty()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let mut added = 0;
                    let mut problem = None;
                    for images in images.chunks(100) {
                        let report = app_core::import_capture_files(&database, images)?;
                        added += report.added;
                        problem = problem.or(report.failures.into_iter().next());
                    }
                    anyhow::Ok((added, problem))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.quitting {
                    return;
                }
                this.history_action_status = match result {
                    Ok((added, None)) => format!("Added {added} from a watched folder"),
                    Ok((added, Some((path, error)))) => format!(
                        "Added {added} from a watched folder · Skipped {}: {error}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    Err(error) => format!("New files were not added: {error:#}"),
                };
                this.refresh_history(None, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes the files and folders that were chosen in the Explorer.
    pub(super) fn take_upload_requests(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async { app_core::take_upload_requests() }).await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(paths) => this.queue_requested_uploads(paths, cx),
                    Err(error) => {
                        this.upload_status = format!("Files from the Explorer not taken: {error:#}")
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn queue_requested_uploads(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let room = MOST_UPLOADS.saturating_sub(self.requested_uploads.len());
        if paths.len() > room {
            self.upload_status = "Too many files at once · Some were not uploaded".into();
        }
        self.requested_uploads.extend(paths.into_iter().take(room));
        self.upload_next_requested(cx);
    }

    /// One after the other; called again whenever other work has ended.
    pub(super) fn upload_next_requested(&mut self, cx: &mut Context<Self>) {
        if self.requested_uploads.is_empty()
            || self.quitting
            || self.upload_cancel.is_some()
            // Right after the start the destination is not known yet.
            || self.upload_config_loading
            || self.settings_loading
        {
            return;
        }
        if self.upload_destination.is_none() {
            self.requested_uploads.clear();
            self.upload_status = "Not uploaded · Set up a destination first".into();
            self.show_control(cx);
            cx.notify();
            return;
        }
        let Some(path) = self.requested_uploads.front().cloned() else {
            return;
        };
        self.begin_upload(UploadSource::Any(path.clone()), cx);
        // Otherwise something else is running and the file keeps its place.
        if self.upload_cancel.is_some() {
            self.requested_uploads.pop_front();
            self.show_upload_start(Some(path), cx);
        }
    }

    /// One after the other; called again whenever other work has ended.
    pub(super) fn upload_next_watched(&mut self, cx: &mut Context<Self>) {
        if self.watched.uploads.is_empty() || self.quitting || self.upload_cancel.is_some() {
            return;
        }
        if self.upload_destination.is_none() {
            self.watched.uploads.clear();
            return;
        }
        let Some(path) = self.watched.uploads.front().cloned() else {
            return;
        };
        self.begin_upload(UploadSource::File(path), cx);
        // Otherwise something else is running and the file keeps its place.
        if self.upload_cancel.is_some() {
            self.watched.uploads.pop_front();
        }
    }

    pub(super) fn add_watched_folder(&mut self, cx: &mut Context<Self>) {
        if self.settings_loading || self.settings_saving || self.quitting {
            return;
        }
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Choose a folder to watch")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = dialog.await else {
                return;
            };
            this.update(cx, |this, cx| {
                let Some(folder) = paths.into_iter().next() else {
                    return;
                };
                let own = this.output_directory.as_ref().is_some_and(|own| folder.starts_with(own))
                    || this
                        .preferences
                        .shortcuts
                        .iter()
                        .any(|shortcut| {
                            !shortcut.folder.is_empty() && folder.starts_with(&shortcut.folder)
                        });
                match folder.to_str() {
                    _ if own => {
                        this.settings_status =
                            "Your own screenshots are in the library already. Choose another folder."
                                .into();
                    }
                    Some(folder) => {
                        let folder = folder.to_owned();
                        this.change_preferences(
                            |preferences| {
                                if !preferences.watched_folders.contains(&folder) {
                                    preferences.watched_folders.push(folder);
                                }
                            },
                            cx,
                        );
                    }
                    None => this.settings_status = "This folder name cannot be stored".into(),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::test::TestWindowExt as _;
    use std::{
        io::{Read as _, Write as _},
        net::{TcpListener, TcpStream},
    };

    /// Answers one upload with a link and returns what was sent.
    fn receive(mut stream: TcpStream, number: usize) -> Vec<u8> {
        stream.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
        let mut sent = Vec::new();
        while !sent.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            stream.read_exact(&mut byte).unwrap();
            sent.push(byte[0]);
        }
        let headers = String::from_utf8(std::mem::take(&mut sent)).unwrap().to_lowercase();
        let length = headers.lines().find_map(|line| line.strip_prefix("content-length:"));
        sent.resize(length.unwrap().trim().parse().unwrap(), 0);
        stream.read_exact(&mut sent).unwrap();
        let link = format!("https://example.invalid/{number}");
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{link}",
            link.len()
        )
        .unwrap();
        sent
    }

    #[gpui::test]
    fn files_and_folders_from_the_explorer_are_sent_one_after_the_other(
        cx: &mut gpui::TestAppContext,
    ) {
        let root = std::env::temp_dir().join(format!("shotlet-explorer-{}", app_core::cuid2(12)));
        let folder = root.join("Notes");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(root.join("one.txt"), "first file").unwrap();
        std::fs::write(root.join("clip.mp4"), "no real video").unwrap();
        image::RgbaImage::new(40, 30).save(root.join("dot.png")).unwrap();
        std::fs::write(folder.join("inside.txt"), "x").unwrap();
        let paths = || vec![root.join("one.txt"), folder.clone()];
        let handle = crate::ui_tests::open_workspace(cx);

        // Without a destination nothing waits for one.
        handle
            .update(cx, |this, _, cx| {
                this.upload_destination = None;
                this.upload_config_loading = true;
                this.queue_requested_uploads(paths(), cx);
                assert_eq!(this.requested_uploads.len(), 2, "the start is not over");
                this.upload_config_loading = false;
                this.upload_next_requested(cx);
                assert!(this.requested_uploads.is_empty() && this.upload_cancel.is_none());
                assert_eq!(this.upload_status, "Not uploaded · Set up a destination first");
            })
            .unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            [0, 1, 2, 3].map(|number| receive(listener.accept().unwrap().0, number))
        });
        let destination = app_core::UploadDestination::manual(
            format!("http://{address}/upload"),
            app_core::UploadMethod::Post,
            "file".into(),
            None,
            true,
        )
        .unwrap();
        handle
            .update(cx, |this, _, cx| {
                this.upload_destination = Some(destination);
                // The clipboard belongs to whoever runs the tests.
                this.preferences.copy_upload_link = false;
                this.preferences.sounds = false;
                this.history_database = Some(root.join("history.sqlite3"));
                let mut paths = paths();
                paths.extend([root.join("clip.mp4"), root.join("dot.png")]);
                this.queue_requested_uploads(paths, cx);
                assert_eq!(this.requested_uploads.len(), 3, "the first one is running");
            })
            .unwrap();
        cx.run_until_parked();
        let sent = server.join().unwrap();
        let has = |sent: &[u8], part: &[u8]| sent.windows(part.len()).any(|bytes| bytes == part);
        assert!(has(&sent[0], b"first file"));
        assert!(has(&sent[1], b"PK\x03\x04") && has(&sent[1], b"inside.txt"));
        handle
            .update(cx, |this, _, cx| {
                assert!(this.requested_uploads.is_empty() && this.upload_cancel.is_none());
                assert_eq!(this.upload_url.as_deref(), Some("https://example.invalid/3"));
                // The message of the last file is open and has its picture.
                assert_eq!(this.messages.shown_picture(cx), Some(Some([40, 30])));
            })
            .unwrap();
        let uploads = app_core::upload_history_page(&root.join("history.sqlite3"), None, || false);
        let names: Vec<_> = uploads.unwrap().into_iter().map(|entry| entry.filename).collect();
        assert_eq!(names.iter().map(|name| &**name).collect::<Vec<_>>(), ["dot.png", "clip.mp4", "Notes.zip", "one.txt"]);

        // The link of the upload as a code.
        handle
            .update(cx, |this, _, cx| this.open_qr_dialog(this.upload_url.clone(), cx))
            .unwrap();
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find("qr-code-text").value(), Some("https://example.invalid/3"));
        })
        .unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
