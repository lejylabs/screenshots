//! Result of a capture or upload on the desktop unless the app window is in front.
//! Windows shows a small window with actions; other systems use their own notifications.
use super::*;

/// Title, detail, buttons and their padding.
const TEXT_HEIGHT: f32 = 106.;

/// Width of the message and the height of the picture in it.
fn message_size(choice: app_core::MessagePreview, picture: Option<[u32; 2]>) -> [f32; 2] {
    use app_core::MessagePreview as Preview;
    let limit = match choice {
        Preview::Off => [340, 0],
        Preview::Small => [340, 120],
        Preview::Medium => [340, 220],
        Preview::Large => [520, 380],
    };
    let height = picture
        .filter(|_| limit[1] > 0)
        .map_or(0, |picture| fit_inside(picture, limit)[1].max(32));
    [limit[0] as f32, height as f32]
}

fn message_origin(
    corner: app_core::ScreenCorner,
    area: Bounds<Pixels>,
    extent: gpui::Size<Pixels>,
) -> gpui::Point<Pixels> {
    use app_core::ScreenCorner as Corner;
    let gap = px(16.);
    let left = area.left() + gap;
    let right = area.right() - extent.width - gap;
    let top = area.top() + gap;
    let bottom = area.bottom() - extent.height - gap;
    match corner {
        Corner::BottomRight => point(right, bottom),
        Corner::BottomLeft => point(left, bottom),
        Corner::TopRight => point(right, top),
        Corner::TopLeft => point(left, top),
    }
}

/// The message window and what still has to happen once a capture is copied and saved.
#[derive(Default)]
pub(super) struct Messages {
    /// Set by a finished capture; taken when its outputs are done.
    follow_up: Option<FollowUp>,
    pending: Option<Content>,
    /// Thumbnail of a capture made from the tray, only until its message takes it.
    picture: Option<Arc<gpui::RenderImage>>,
    open: Option<WindowHandle<DesktopMessage>>,
    /// Hidden before a capture so it never appears in the picture; removed afterwards.
    hidden: Option<WindowHandle<DesktopMessage>>,
    timer: Option<gpui::Task<()>>,
    /// The picture of an uploaded file is being made; its message follows with it.
    #[cfg(target_os = "windows")]
    file_picture: Option<gpui::Task<()>>,
}

pub(super) struct FollowUp {
    profile: CaptureOutputProfile,
    single: bool,
    upload: bool,
    /// Chosen for this capture; a later one can use another.
    destination: Option<app_core::UploadDestination>,
    /// What the shortcut of this capture chose for its file.
    pub(super) place: shortcut_tasks::SavePlace,
}

#[derive(Clone)]
struct Content {
    title: &'static str,
    /// Follow the running upload instead of only naming the capture result.
    upload: bool,
    picture: Option<Arc<gpui::RenderImage>>,
    /// A recording and its description; it is not part of the image library.
    file: Option<(PathBuf, String)>,
}

impl Content {
    fn picture_pixels(&self) -> Option<[u32; 2]> {
        let size = self.picture.as_ref()?.size(0);
        Some([size.width.0 as u32, size.height.0 as u32])
    }
}

impl Messages {
    pub(super) fn idle(&self) -> bool {
        self.open.is_none() && self.pending.is_none()
    }

    /// Size of the picture in the open message.
    #[cfg(all(test, target_os = "windows"))]
    pub(super) fn shown_picture(&self, cx: &App) -> Option<Option<[u32; 2]>> {
        Some(self.open?.read(cx).ok()?.content.picture_pixels())
    }

    pub(super) fn drain(&mut self) -> impl Iterator<Item = AnyWindowHandle> {
        self.timer = None;
        self.pending = None;
        self.picture = None;
        #[cfg(target_os = "windows")]
        {
            self.file_picture = None;
        }
        self.open
            .take()
            .into_iter()
            .chain(self.hidden.take())
            .map(Into::into)
    }
}

/// The address comes from a server, so nothing but a web page may open.
fn open_link(link: &str, cx: &App) {
    if link.starts_with("https://") || link.starts_with("http://") {
        cx.open_url(link);
    }
}

fn done_title(profile: CaptureOutputProfile) -> &'static str {
    match (profile.copies(), profile.saves()) {
        (true, true) => "Copied and saved",
        (true, false) => "Copied",
        _ => "Saved",
    }
}

/// A small picture of a file that is uploaded; other kinds of files have none. Call on a worker.
#[cfg(target_os = "windows")]
fn file_picture(path: &std::path::Path) -> Option<image::RgbaImage> {
    let made = match app_core::upload_extension(path).as_str() {
        "png" | "jpg" | "jpeg" | "webp" => app_core::load_image_thumbnail(path, || false),
        // Without a limit the video keeps its own size.
        "mp4" | "m4v" | "mov" | "gif" | "m4a" => {
            app_core::load_recording_preview(path, u32::MAX, u32::MAX, || false)
                .map(|(picture, _)| picture)
        }
        _ => return None,
    };
    made.inspect_err(|error| tracing::debug!(%error, "no picture for an upload")).ok()
}

impl CaptureWorkspace {
    /// Shows an upload that was started outside the app window while it runs.
    #[cfg(target_os = "windows")]
    pub(super) fn show_upload_start(&mut self, path: Option<PathBuf>, cx: &mut Context<Self>) {
        if !self.preferences.desktop_message {
            return;
        }
        let path =
            path.filter(|_| self.preferences.message_preview != app_core::MessagePreview::Off);
        // Replacing the task drops what the upload before this one still waited for.
        self.messages.file_picture = Some(cx.spawn(async move |this, cx| {
            let picture = match path {
                Some(path) => cx.background_spawn(async move { file_picture(&path) }).await,
                None => None,
            };
            this.update(cx, |this, cx| {
                this.messages.file_picture = None;
                if this.quitting {
                    return;
                }
                let plain = picture.is_none()
                    && this.messages.open.is_some_and(|open| {
                        open.read(cx).is_ok_and(|open| {
                            open.content.upload && open.content.picture.is_none()
                        })
                    });
                if plain {
                    // The open message already follows whatever is uploaded.
                    this.restart_message_timer(cx);
                } else {
                    this.show_content("Upload", true, picture.map(thumbnail_render_image), cx);
                }
            })
            .ok();
        }));
    }

    pub(super) fn expect_follow_up(&mut self, profile: CaptureOutputProfile, images: usize) {
        let task = self.shortcut_task.take();
        self.messages.follow_up = Some(FollowUp {
            profile,
            single: images == 1,
            place: task.as_ref().map(shortcut_tasks::ShortcutTask::place).unwrap_or_default(),
            upload: self.preferences.upload_after_capture
                || task.is_some_and(|task| task.uploads()),
            destination: self
                .upload_destination
                .clone()
                .filter(|_| !self.upload_config_loading),
        });
    }

    pub(super) fn take_follow_up(&mut self) -> Option<FollowUp> {
        self.messages.follow_up.take()
    }

    /// Runs once per capture after copying and saving. A failure already opened the app window.
    pub(super) fn follow_up_capture(
        &mut self,
        follow_up: Option<FollowUp>,
        source: Option<output_queue::FollowUpSource>,
        pixels: Option<Arc<image::RgbaImage>>,
        show: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(FollowUp {
            profile,
            single,
            upload: wanted,
            destination,
            ..
        }) = follow_up.filter(|_| !self.quitting) else {
            return;
        };
        if single {
            let file = match &source {
                Some(output_queue::FollowUpSource::File(path)) => Some(path.clone()),
                _ => None,
            };
            let uploads = wanted && destination.is_some();
            self.run_after_capture(after_capture::Finished { file, pixels }, show, uploads, cx);
        }
        let mut upload = false;
        if wanted {
            if !single {
                self.upload_status = "Not uploaded · Several images were captured at once".into();
            } else if let Some(destination) = destination {
                if let Some(source) = source {
                    self.queue_upload(source, destination, false, cx);
                    upload = self.upload_cancel.is_some();
                }
            } else {
                self.upload_status = "Not uploaded · Set up a destination first".into();
            }
        }
        if show {
            #[cfg(target_os = "windows")]
            if self.preferences.sounds {
                cx.background_spawn(async { app_core::system_sound(true) }).detach();
            }
            self.show_message(done_title(profile), upload, cx);
        }
    }

    pub(super) fn follow_up_upload(&mut self, probe: bool, cx: &mut Context<Self>) {
        if probe || self.quitting {
            return;
        }
        // Links are cleared when an upload starts, so this one belongs to the upload that ended.
        let link = self.upload_url.clone();
        #[cfg(target_os = "windows")]
        if self.preferences.sounds && !self.upload_cancel_requested {
            let success = link.is_some();
            cx.background_spawn(async move { app_core::system_sound(success) }).detach();
        }
        if self.preferences.open_upload_link
            && let Some(link) = link
        {
            open_link(&link, cx);
        }
        #[cfg(target_os = "windows")]
        if self.messages.file_picture.is_some() {
            return;
        }
        if self.messages.idle() {
            self.show_message("Upload", true, cx);
        } else {
            self.restart_message_timer(cx);
        }
    }

    /// Without an app window nothing else would show or release the thumbnail.
    pub(super) fn keep_message_picture(&mut self, render: Arc<gpui::RenderImage>) {
        if cfg!(target_os = "windows") && self.preferences.desktop_message {
            self.messages.picture = Some(render);
        }
    }

    /// Shows a message that became ready while the graphics were being detached.
    #[cfg(target_os = "windows")]
    pub(super) fn show_waiting_message(&mut self, cx: &mut Context<Self>) {
        if self.quitting {
            self.messages.pending = None;
        } else if let Some(content) = self.messages.pending.take() {
            self.present(content, cx);
        }
    }

    /// Whether the user is looking at the app window, which shows the result itself. Open behind
    /// other windows it shows nothing.
    fn shows_results(&self, cx: &App) -> bool {
        self.control.is_some() && self.control == cx.active_window()
    }

    fn show_message(&mut self, title: &'static str, upload: bool, cx: &mut Context<Self>) {
        let picture = self.messages.picture.take().or_else(|| self.last_render.clone());
        let picture = picture.filter(|_| !upload || !self.upload_other);
        self.show_content(title, upload, picture, cx);
    }

    fn show_content(
        &mut self,
        title: &'static str,
        upload: bool,
        picture: Option<Arc<gpui::RenderImage>>,
        cx: &mut Context<Self>,
    ) {
        if !self.preferences.desktop_message
            || self.shows_results(cx)
            || (self.switching_graphics && cfg!(not(target_os = "windows")))
            || self.capturing
            || self.preview_active
            || self.editor.is_some()
        {
            return;
        }
        let content = Content {
            title,
            upload,
            picture,
            file: None,
        };
        if cfg!(not(target_os = "windows")) {
            // One plain message; an upload reports again when it is finished.
            let running = upload && self.upload_cancel.is_some();
            let body = if upload && !running {
                self.upload_status.clone()
            } else {
                self.capture_size()
            };
            tools::notify(title, body, cx);
            return;
        }
        self.present(content, cx);
    }

    fn present(&mut self, content: Content, cx: &mut Context<Self>) {
        self.messages.pending = Some(content);
        if self.switching_graphics {
            // `retire_ui` shows it as soon as the graphics are detached.
            return;
        }
        if self.graphics {
            self.open_message(cx);
        } else {
            self.attach_ui(UiRequest::Message, cx);
        }
    }

    /// Also shown over the open app window, because recordings are not in its library.
    #[cfg(target_os = "windows")]
    pub(super) fn show_file_message(
        &mut self,
        title: &'static str,
        path: PathBuf,
        detail: String,
        cx: &mut Context<Self>,
    ) {
        if !self.preferences.desktop_message || self.switching_graphics {
            return;
        }
        let file = Some((path, detail));
        self.present(
            Content {
                title,
                upload: false,
                picture: None,
                file,
            },
            cx,
        );
    }

    fn capture_size(&self) -> String {
        self.last_capture
            .as_ref()
            .map(|shot| format!("{} × {}", shot.width, shot.height))
            .or_else(|| {
                self.last_saved
                    .as_ref()?
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "Screenshot ready".into())
    }

    pub(super) fn open_message(&mut self, cx: &mut Context<Self>) {
        let Some(mut content) = self.messages.pending.take() else {
            return;
        };
        let Some(display) = cx.primary_display() else {
            return;
        };
        let area = display.visible_bounds();
        let [width, picture] =
            message_size(self.preferences.message_preview, content.picture_pixels());
        if picture == 0. {
            content.picture = None;
        }
        let extent = size(px(width), px(TEXT_HEIGHT + picture));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: message_origin(self.preferences.message_corner, area, extent),
                size: extent,
            })),
            display_id: Some(display.id()),
            titlebar: None,
            focus: false,
            show: true,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        };
        let owner = cx.entity();
        if let Some(previous) = self.messages.open.take() {
            remove(previous, cx);
        }
        // The first frame reads this controller, so the window opens after the current update.
        self.switching_graphics = true;
        cx.defer(move |cx| {
            let content_owner = owner.clone();
            let opened = cx.open_kit_window(options, move |_, cx| {
                cx.new(|cx| DesktopMessage::new(content_owner, content, cx))
            });
            owner.update(cx, |this, cx| {
                this.switching_graphics = false;
                match opened {
                    Ok(handle) => {
                        this.messages.open = Some(handle);
                        this.restart_message_timer(cx);
                    }
                    Err(error) => tracing::warn!(%error, "could not show the result message"),
                }
                #[cfg(target_os = "windows")]
                this.run_waiting_event(cx);
                this.finish_quit_if_idle(cx);
            });
        });
    }

    /// One timer per message; a running upload keeps the message open until it reports.
    fn restart_message_timer(&mut self, cx: &mut Context<Self>) {
        self.messages.timer = None;
        let seconds = self.preferences.message_seconds;
        if self.messages.open.is_none() || self.upload_cancel.is_some() || seconds == 0 {
            return;
        }
        self.messages.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(seconds.into()))
                .await;
            this.update(cx, |this, cx| this.close_message(cx)).ok();
        }));
    }

    pub(super) fn close_message(&mut self, cx: &mut Context<Self>) {
        self.messages.timer = None;
        self.messages.pending = None;
        if let Some(handle) = self.messages.open.take() {
            remove(handle, cx);
        }
        self.finish_quit_if_idle(cx);
    }

    /// Hides the message before a capture; the capture waits for the returned window.
    #[cfg(target_os = "windows")]
    pub(super) fn hide_message(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<app_core::DesktopWindow> {
        app_core::close_pick_menu();
        self.messages.timer = None;
        self.messages.pending = None;
        let handle = self.messages.open.take()?;
        let native = handle
            .update(cx, |_, window, _| {
                let native = native_window(window).ok()?;
                native.request_visible(false).ok()?;
                Some(native)
            })
            .ok()
            .flatten();
        self.messages.hidden = Some(handle);
        native
    }

    pub(super) fn remove_hidden_message(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.messages.hidden.take() {
            remove(handle, cx);
        }
    }
}

fn remove(handle: WindowHandle<DesktopMessage>, cx: &mut App) {
    cx.defer(move |cx| {
        handle
            .update(cx, |_, window, _| window.remove_window())
            .ok();
    });
}

pub(super) struct DesktopMessage {
    owner: gpui::Entity<CaptureWorkspace>,
    content: Content,
    _owner_changes: gpui::Subscription,
}

impl DesktopMessage {
    fn new(
        owner: gpui::Entity<CaptureWorkspace>,
        content: Content,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            _owner_changes: cx.observe(&owner, |_, _, cx| cx.notify()),
            owner,
            content,
        }
    }
}

impl Render for DesktopMessage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::ActiveTheme as _;
        use workspace::ui_button;
        let state = self.owner.read(cx);
        let running = self.content.upload && state.upload_cancel.is_some();
        let link = self
            .content
            .upload
            .then(|| state.upload_url.clone())
            .flatten();
        let title = match (self.content.upload, running, &link) {
            (true, true, _) => "Uploading…",
            (true, false, Some(_)) => "Uploaded",
            (true, false, None) => "Not uploaded",
            _ => self.content.title,
        };
        let detail = if self.content.upload {
            state.upload_status.clone()
        } else if let Some((_, detail)) = &self.content.file {
            detail.clone()
        } else {
            state.capture_size()
        };
        let can_upload = !self.content.upload && state.upload_destination.is_some();
        let recorded = self.content.file.as_ref().map(|(path, _)| path.clone());
        let editable =
            recorded.is_none() && (state.last_capture.is_some() || state.last_saved.is_some());
        let saved = recorded.or_else(|| state.last_saved.clone());
        let owner = self.owner.clone();
        let act = move |action: fn(&mut CaptureWorkspace, &mut Context<CaptureWorkspace>)| {
            let owner = owner.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let owner = owner.clone();
                // The action may open or close windows; leave this one first.
                cx.defer(move |cx| owner.update(cx, action));
            }
        };
        let colors = cx.theme().colors;
        div()
            .id("desktop-message")
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.background)
            .text_color(colors.foreground)
            .border_1()
            .border_color(colors.border)
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.owner.update(cx, |owner, cx| {
                    if *hovered {
                        owner.messages.timer = None;
                    } else {
                        owner.restart_message_timer(cx);
                    }
                });
            }))
            .children(self.content.picture.clone().map(|picture| {
                div()
                    .id("message-picture")
                    .flex_1()
                    .min_h_0()
                    .p_px()
                    .bg(colors.muted)
                    .child(
                        gpui::img(gpui::ImageSource::Render(picture))
                            .size_full()
                            .object_fit(gpui::ObjectFit::ScaleDown),
                    )
                    // The same as the Edit button, on a larger target.
                    .when(editable && !running, |view| {
                        view.cursor_pointer().on_click(act(|this, cx| {
                            this.open_redaction_editor(cx);
                            this.close_message(cx);
                        }))
                    })
            }))
            .child(
                div()
                    .flex_none()
                    .h(px(TEXT_HEIGHT - 2.))
                    .min_w_0()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(title)))
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(colors.muted_foreground)
                            .child(tr(detail)),
                    )
                    .child(
                        div()
                            .mt_auto()
                            .flex()
                            .gap_1()
                            .when(editable && !running, |row| {
                                row.child(ui_button(
                                    cx,
                                    "message-edit",
                                    "Edit",
                                    false,
                                    false,
                                    act(|this, cx| {
                                        this.open_redaction_editor(cx);
                                        this.close_message(cx);
                                    }),
                                ))
                            })
                            .when(editable && !self.content.upload, |row| {
                                row.child(ui_button(
                                    cx,
                                    "message-pin",
                                    "Pin",
                                    false,
                                    false,
                                    act(|this, cx| {
                                        this.pin_latest(cx);
                                        this.close_message(cx);
                                    }),
                                ))
                            })
                            .when(can_upload, |row| {
                                row.child(ui_button(
                                    cx,
                                    "message-upload",
                                    "Upload",
                                    false,
                                    false,
                                    act(CaptureWorkspace::upload_from_message),
                                ))
                            })
                            .when(running, |row| {
                                row.child(ui_button(
                                    cx,
                                    "message-cancel-upload",
                                    "Cancel",
                                    false,
                                    false,
                                    act(CaptureWorkspace::cancel_upload),
                                ))
                            })
                            .when(link.is_some(), |row| {
                                row.child(ui_button(
                                    cx,
                                    "message-copy-link",
                                    "Copy link",
                                    false,
                                    false,
                                    act(|this, cx| {
                                        if let Some(url) = this.upload_url.clone() {
                                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                                url,
                                            ));
                                            this.clipboard_status = "Link copied".into();
                                        }
                                        this.close_message(cx);
                                    }),
                                ))
                            })
                            .when_some(saved.filter(|_| !running), |row, path| {
                                let owner = self.owner.clone();
                                row.child(ui_button(
                                    cx,
                                    "message-folder",
                                    "Folder",
                                    false,
                                    false,
                                    move |_, _, cx| {
                                        cx.reveal_path(&path);
                                        let owner = owner.clone();
                                        cx.defer(move |cx| {
                                            owner.update(cx, |this, cx| this.close_message(cx))
                                        });
                                    },
                                ))
                            })
                            .child(ui_button(
                                cx,
                                "message-close",
                                "Close",
                                false,
                                false,
                                act(CaptureWorkspace::close_message),
                            )),
                    ),
            )
    }
}

impl CaptureWorkspace {
    fn upload_from_message(&mut self, cx: &mut Context<Self>) {
        let file = self
            .messages
            .open
            .and_then(|handle| handle.read(cx).ok()?.content.file.clone());
        match file {
            Some((path, _)) => self.begin_upload(UploadSource::File(path), cx),
            None => self.start_upload(cx),
        }
        let running = self.upload_cancel.is_some();
        if let Some(handle) = self.messages.open {
            handle
                .update(cx, |message, _, cx| {
                    message.content.upload = running;
                    cx.notify();
                })
                .ok();
        }
        self.restart_message_timer(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    fn destination() -> app_core::UploadDestination {
        app_core::UploadDestination::manual(
            "https://kept.invalid/upload".into(),
            app_core::UploadMethod::Post,
            "file".into(),
            None,
            false,
        )
        .unwrap()
    }

    #[gpui::test]
    fn a_capture_uploads_only_when_asked_and_only_after_its_outputs(cx: &mut TestAppContext) {
        let handle = crate::ui_tests::open_workspace(cx);
        handle.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        handle
            .update(cx, |this, _, cx| {
                let file =
                    || Some(output_queue::FollowUpSource::File("private-synthetic.png".into()));
                // A destination alone never uploads.
                this.upload_destination = Some(destination());
                this.expect_follow_up(CaptureOutputProfile::SaveAndCopy, 1);
                let follow_up = this.take_follow_up();
                this.follow_up_capture(follow_up, file(), None, true, cx);
                assert!(this.outputs_waiting_for_upload().is_empty());

                // The next capture may be saving already; the upload waits and keeps its own
                // destination.
                this.preferences.upload_after_capture = true;
                this.saving = true;
                this.expect_follow_up(CaptureOutputProfile::SaveAndCopy, 1);
                let follow_up = this.take_follow_up();
                let kept = destination().origin();
                this.upload_destination = Some(
                    app_core::UploadDestination::manual(
                        "https://later.invalid/upload".into(),
                        app_core::UploadMethod::Post,
                        "file".into(),
                        None,
                        false,
                    )
                    .unwrap(),
                );
                this.follow_up_capture(follow_up, file(), None, true, cx);
                assert!(this.upload_cancel.is_none());
                assert_eq!(this.outputs_waiting_for_upload(), [kept]);
                this.quitting = true;
                this.saving = false;
                this.upload_next_capture(cx);
                assert!(this.outputs_waiting_for_upload().is_empty());
                this.quitting = false;

                this.expect_follow_up(CaptureOutputProfile::SaveOnly, 2);
                let follow_up = this.take_follow_up();
                this.follow_up_capture(follow_up, file(), None, true, cx);
                assert!(this.upload_status.contains("Several images"));
                this.upload_destination = None;
                this.expect_follow_up(CaptureOutputProfile::CopyOnly, 1);
                let follow_up = this.take_follow_up();
                this.follow_up_capture(follow_up, file(), None, true, cx);
                assert!(this.upload_status.contains("Set up a destination"));
                assert!(this.upload_cancel.is_none());
                // The app window in front already shows the result.
                assert!(this.shows_results(cx) && this.messages.idle());
            })
            .unwrap();
    }

    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn the_message_shows_while_the_app_window_is_behind_others(cx: &mut TestAppContext) {
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                assert!(this.control.is_some() && !this.shows_results(cx));
                this.show_message("Copied", false, cx);
                assert!(this.switching_graphics || !this.messages.idle());
                this.quitting = true;
            })
            .unwrap();
    }

    #[cfg(target_os = "windows")]
    #[gpui::test]
    fn a_tray_capture_keeps_its_preview_while_the_graphics_detach(cx: &mut TestAppContext) {
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                let control = this.control.take();
                this.resident = true;
                this.switching_graphics = true;
                let picture = thumbnail_render_image(image::RgbaImage::new(40, 30));
                this.replace_last_render(picture, cx);
                assert!(this.last_render.is_none());
                this.show_message("Copied", false, cx);
                assert!(this.messages.picture.is_none());
                let waiting = this.messages.pending.take().expect("shown after the detach");
                assert_eq!(waiting.picture_pixels(), Some([40, 30]));
                this.resident = false;
                this.switching_graphics = false;
                this.control = control;
            })
            .unwrap();
    }

    #[test]
    fn the_message_follows_the_picture_and_stays_in_its_corner() {
        use app_core::{MessagePreview as Preview, ScreenCorner as Corner};
        assert_eq!(fit_inside([1280, 720], [960, 720]), [960, 540]);
        assert_eq!(fit_inside([300, 9000], [960, 720]), [24, 720]);
        assert_eq!(fit_inside([20, 10], [960, 720]), [20, 10]);
        assert_eq!(message_size(Preview::Off, Some([960, 540])), [340., 0.]);
        assert_eq!(message_size(Preview::Medium, None), [340., 0.]);
        assert_eq!(message_size(Preview::Medium, Some([960, 540])), [340., 191.]);
        assert_eq!(message_size(Preview::Medium, Some([24, 720])), [340., 220.]);
        assert_eq!(message_size(Preview::Medium, Some([200, 4])), [340., 32.]);
        let area = Bounds::new(point(px(-800.), px(40.)), size(px(800.), px(600.)));
        for corner in Corner::ALL {
            let extent = size(px(520.), px(478.));
            let message = Bounds::new(message_origin(corner, area, extent), extent);
            assert!(message.left() >= area.left() && message.right() <= area.right());
            assert!(message.top() >= area.top() && message.bottom() <= area.bottom());
        }
    }

    #[gpui::test]
    fn the_link_is_copied_only_when_wanted(cx: &mut TestAppContext) {
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, _| {
                assert!(this.link_clipboard().is_some());
                this.preferences.copy_upload_link = false;
                assert!(this.link_clipboard().is_none());
            })
            .unwrap();
        assert!(copy_link(None, "https://kept.invalid/a", std::path::Path::new("a.png")).contains("Clipboard unchanged"));
    }

    #[cfg(target_os = "windows")]
    #[test]
    #[ignore = "shows the message window with a synthetic picture; no capture, file or clipboard output"]
    fn message_pictures_and_timeout() {
        let output =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/ui-preview/message");
        let result = Arc::new(Mutex::new(None));
        let report = result.clone();
        gpui_platform::application()
            .with_assets(assets::AppAssets)
            .run(move |cx| {
                cx.set_quit_mode(gpui::QuitMode::Explicit);
                let owner = cx.new(|cx| CaptureWorkspace::with_native_services(None, false, cx));
                cx.spawn(async move |cx| {
                    let checked: Result<(), String> = async {
                        let pause = |cx: &mut gpui::AsyncApp, ms| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(ms))
                        };
                        let pixels = Arc::new(image::RgbaImage::from_fn(1280, 720, |x, y| {
                            image::Rgba([(x / 6) as u8, (y / 4) as u8, 170, 255])
                        }));
                        let shot = CapturedImage {
                            desktop_layout: None,
                            display_id: "synthetic".into(),
                            window_id: None,
                            width: 1280,
                            height: 720,
                            png_path: "synthetic.png".into(),
                            pixels,
                            elapsed_ms: 0,
                            source_format: app_core::PixelFormat::Rgba8UnormSrgb,
                            display_geometry: None,
                        };
                        owner.update(cx, |this, cx| {
                            this.graphics = true;
                            // Without a tray the resident app would quit with its last window.
                            this.resident = false;
                            // A message under a resting pointer waits, so stay away from it.
                            let center = cx.primary_display().unwrap().bounds().center();
                            if app_core::cursor_position()
                                .is_some_and(|[x, _]| x as f32 > f32::from(center.x))
                            {
                                this.preferences.message_corner =
                                    app_core::ScreenCorner::BottomLeft;
                            }
                            this.last_render = Some(render_thumbnail(&shot));
                            this.last_capture = Some(shot);
                            this.last_saved = Some("C:/synthetic/2026-12-26.png".into());
                            this.upload_destination = Some(destination());
                            this.show_message("Copied and saved", false, cx);
                        });
                        for name in ["captured", "uploaded"] {
                            pause(cx, 400).await;
                            let handle = owner
                                .read_with(cx, |this, _| this.messages.open)
                                .ok_or("message did not open")?;
                            let id = handle
                                .update(cx, |_, window, _| {
                                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                                    match HasWindowHandle::window_handle(window).unwrap().as_raw() {
                                        RawWindowHandle::Win32(handle) => {
                                            handle.hwnd.get().to_string()
                                        }
                                        _ => unreachable!(),
                                    }
                                })
                                .map_err(|e| e.to_string())?;
                            crate::tests::save_ui_probe_window(
                                &output,
                                &format!("{name}.png"),
                                &id,
                            )?;
                            owner.update(cx, |this, cx| {
                                this.upload_status = "Uploaded 2026-12-26.png · Link copied".into();
                                this.upload_url = Some("https://kept.invalid/a".into());
                                this.show_message("Upload", true, cx);
                            });
                        }
                        for name in ["recorded", "recording-bar"] {
                            let handle: gpui::AnyWindowHandle = if name == "recorded" {
                                owner.update(cx, |this, cx| {
                                    this.show_file_message(
                                        "Video saved",
                                        "C:/synthetic/Recording.mp4".into(),
                                        "1280 × 720 · 0:42 · 5.3 MB".into(),
                                        cx,
                                    );
                                });
                                pause(cx, 400).await;
                                owner
                                    .read_with(cx, |this, _| this.messages.open)
                                    .ok_or("recording message did not open")?
                                    .into()
                            } else {
                                let bar = cx
                                    .update(crate::screen_jobs::open_test_bar)
                                    .map_err(|e| e.to_string())?;
                                pause(cx, 400).await;
                                bar
                            };
                            let id = handle
                                .update(cx, |_, window, _| {
                                    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                                    match HasWindowHandle::window_handle(window).unwrap().as_raw() {
                                        RawWindowHandle::Win32(handle) => {
                                            handle.hwnd.get().to_string()
                                        }
                                        _ => unreachable!(),
                                    }
                                })
                                .map_err(|e| e.to_string())?;
                            crate::tests::save_ui_probe_window(
                                &output,
                                &format!("{name}.png"),
                                &id,
                            )?;
                            if name == "recording-bar" {
                                handle
                                    .update(cx, |_, window, _| window.remove_window())
                                    .map_err(|e| e.to_string())?;
                            }
                        }
                        pause(cx, 7000).await;
                        if cx.update(|cx| !cx.windows().is_empty()) {
                            return Err("message stayed open".into());
                        }
                        owner.update(cx, |this, cx| this.pin_latest(cx));
                        pause(cx, 500).await;
                        let pin = cx
                            .update(|cx| cx.windows().first().copied())
                            .ok_or("pin did not open")?;
                        let id = pin
                            .update(cx, |_, window, _| {
                                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                                match HasWindowHandle::window_handle(window).unwrap().as_raw() {
                                    RawWindowHandle::Win32(handle) => handle.hwnd.get().to_string(),
                                    _ => unreachable!(),
                                }
                            })
                            .map_err(|e| e.to_string())?;
                        crate::tests::save_ui_probe_window(&output, "pin.png", &id)?;
                        pin.update(cx, |_, window, _| window.remove_window())
                            .map_err(|e| e.to_string())?;
                        pause(cx, 100).await;
                        if owner.read_with(cx, |this, _| this.pins.active()) {
                            return Err("a closed pin still holds the graphics".into());
                        }
                        Ok(())
                    }
                    .await;
                    *report.lock().unwrap() = Some(checked);
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
        result.lock().unwrap().take().expect("no result").unwrap();
    }
}
