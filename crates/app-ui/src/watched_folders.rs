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
                let own = this.output_directory.as_ref().is_some_and(|own| folder.starts_with(own));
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
