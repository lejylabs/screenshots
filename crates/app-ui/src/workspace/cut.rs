//! Keeps a part of a recording or saves it in the other format, always as a new file.
use super::*;
use crate::ui::{Slider, SliderEvent, SliderState, WindowExt as _};
use app_core::{RecordingControl, RecordingCut, RecordingFormat};
use std::time::Duration;

const PICTURE: (u32, u32) = (640, 300);
/// The end shows the last picture that is still part of the recording.
const BEFORE_END: Duration = Duration::from_millis(50);

/// The one cut that is being saved.
pub(crate) struct Cutting {
    control: RecordingControl,
    length: Duration,
    /// Updates the percentage while the file is written.
    _tick: gpui::Task<()>,
}

struct Source {
    id: i64,
    path: PathBuf,
    size: (u32, u32),
    length: Duration,
}

struct CutDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    source: Source,
    format: RecordingFormat,
    range: gpui::Entity<SliderState>,
    start: Duration,
    end: Duration,
    picture: Option<Arc<gpui::RenderImage>>,
    error: Option<String>,
    /// One picture is read at a time; further movements only replace the next one.
    reading: bool,
    wanted: Option<Duration>,
    _moved: gpui::Subscription,
}

fn exact_clock(at: Duration) -> String {
    format!("{}.{}", clock(at), at.subsec_millis() / 100)
}

impl CutDialog {
    fn new(
        owner: gpui::WeakEntity<CaptureWorkspace>,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let seconds = source.length.as_secs_f32();
        let range = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(seconds)
                .step(0.1)
                .default_value((0., seconds))
        });
        let moved = cx.subscribe_in(&range, window, |this, _, event, window, cx| {
            let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
            let time = |seconds: f32| Duration::from_millis((seconds.max(0.) * 1000.) as u64);
            let (start, mut end) = (time(value.start()), time(value.end()));
            if value.end() + 0.1 > this.source.length.as_secs_f32() {
                // The steps of the slider may miss the exact end.
                end = this.source.length;
            }
            let show = if start != this.start {
                start
            } else if end != this.end {
                end.saturating_sub(BEFORE_END)
            } else {
                return;
            };
            (this.start, this.end) = (start, end);
            this.show(show, window, cx);
            cx.notify();
        });
        let format = if source.path.extension().is_some_and(|kind| kind == "gif") {
            RecordingFormat::Gif
        } else {
            RecordingFormat::Video
        };
        let mut this = Self {
            owner,
            format,
            range,
            start: Duration::ZERO,
            end: source.length,
            source,
            picture: None,
            error: None,
            reading: false,
            wanted: None,
            _moved: moved,
        };
        this.show(Duration::ZERO, window, cx);
        this
    }

    fn show(&mut self, at: Duration, window: &mut Window, cx: &mut Context<Self>) {
        self.wanted = Some(at);
        if self.reading {
            return;
        }
        self.reading = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok(Some((path, size, at))) = this.update(cx, |this, _| {
                    let at = this.wanted.take();
                    this.reading = at.is_some();
                    at.map(|at| (this.source.path.clone(), this.source.size, at))
                }) else {
                    return;
                };
                let picture = cx
                    .background_spawn(async move {
                        app_core::recording_picture(&path, size, at, PICTURE)
                            .map(thumbnail_render_image)
                            .map_err(|error| format!("{error:#}"))
                    })
                    .await;
                let shown = this.update_in(cx, |this, window, cx| {
                    match picture {
                        Ok(picture) => {
                            if let Some(previous) = this.picture.replace(picture) {
                                window.drop_image(previous).ok();
                            }
                            this.error = None;
                        }
                        Err(error) => this.error = Some(format!("No preview: {error}")),
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    fn problem(&self) -> Option<String> {
        let length = self.end.saturating_sub(self.start);
        if length < Duration::from_millis(100) {
            return Some("Choose a longer part".into());
        }
        (length > self.format.longest()).then(|| {
            format!("A GIF can be at most {} seconds long", self.format.longest().as_secs())
        })
    }
}

impl Render for CutDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let problem = self.problem();
        let busy = self
            .owner
            .read_with(cx, |app, _| app.cutting.is_some() || app.quitting)
            .unwrap_or(true);
        let facts = format!(
            "{} – {} · {} long",
            exact_clock(self.start),
            exact_clock(self.end),
            exact_clock(self.end.saturating_sub(self.start))
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .h(px(PICTURE.1 as f32))
                    .rounded(px(theme::current(cx).radius))
                    .bg(colors.background)
                    .border_1()
                    .border_color(colors.border)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|view| match (&self.error, &self.picture) {
                        (Some(error), _) => view.child(hint(cx, error.clone())),
                        (None, Some(picture)) => view.child(
                            img(picture.clone()).size_full().object_fit(gpui::ObjectFit::Contain),
                        ),
                        _ => view.child(hint(cx, "Reading…")),
                    }),
            )
            .child(
                div().px_2().child(
                    Slider::new(&self.range)
                        .accessibility_label(tr("Start and end of the part to keep")),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().text_sm().child(tr(facts)))
                    .child(
                        RadioGroup::new("cut-format")
                            .layout(gpui::Axis::Horizontal)
                            .children(["Video (MP4)", "GIF"].map(tr))
                            .selected_index(Some(usize::from(self.format == RecordingFormat::Gif)))
                            .on_change(cx.listener(|this, index, _, cx| {
                                this.format = if *index == 1 {
                                    RecordingFormat::Gif
                                } else {
                                    RecordingFormat::Video
                                };
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        hint(
                            cx,
                            problem.clone().unwrap_or_else(|| {
                                "Saved as a new file; the original stays unchanged".into()
                            }),
                        )
                        .flex_1()
                        .text_xs(),
                    )
                    .child(Button::new("cut-cancel").label(tr("Cancel")).on_click(
                        |_, window, cx| window.close_dialog(cx),
                    ))
                    .child(
                        Button::new("cut-save")
                            .primary()
                            .label(tr("Save"))
                            .disabled(busy || problem.is_some())
                            .on_click(cx.listener(|this, _, window, cx| {
                                let Ok(quality) = this
                                    .owner
                                    .read_with(cx, |app, _| app.preferences.recording.quality)
                                else {
                                    return;
                                };
                                let cut = RecordingCut {
                                    start: this.start,
                                    end: this.end,
                                    format: this.format,
                                    quality,
                                };
                                let (id, path) = (this.source.id, this.source.path.clone());
                                let size = this.source.size;
                                this.owner
                                    .update(cx, |app, cx| app.save_cut(id, path, size, cut, cx))
                                    .ok();
                                window.close_dialog(cx);
                            })),
                    ),
            )
    }
}

impl CaptureWorkspace {
    pub(crate) fn open_cut_dialog(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(control) = self.control else {
            return;
        };
        let Some(entry) = self.history_entries.iter().find(|entry| entry.id == id) else {
            return;
        };
        let Some(length) = self.history_lengths.get(&id).copied() else {
            self.history_status = "This recording is not read yet. Try again in a moment.".into();
            cx.notify();
            return;
        };
        let source = Source {
            id,
            path: entry.path.clone(),
            size: (entry.width, entry.height),
            length,
        };
        let owner = cx.entity().downgrade();
        cx.defer(move |cx| {
            control
                .update(cx, |_, window, cx| {
                    if window.has_active_dialog(cx) {
                        return;
                    }
                    let content = cx.new(|cx| CutDialog::new(owner, source, window, cx));
                    window.open_dialog(cx, move |dialog, _, _| {
                        let shown = content.clone();
                        dialog
                            .title(tr("Trim or convert"))
                            .w(px(PICTURE.0 as f32 + 48.))
                            .on_close(move |_, window, cx| {
                                if let Some(picture) =
                                    shown.update(cx, |content, _| content.picture.take())
                                {
                                    window.drop_image(picture).ok();
                                }
                            })
                            .child(content.clone())
                    });
                })
                .ok();
        });
    }

    fn save_cut(
        &mut self,
        id: i64,
        source: PathBuf,
        size: (u32, u32),
        cut: RecordingCut,
        cx: &mut Context<Self>,
    ) {
        if self.cutting.is_some() || self.quitting {
            return;
        }
        let control = RecordingControl::default();
        self.cutting = Some(Cutting {
            control: control.clone(),
            length: cut.end - cut.start,
            _tick: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(500)).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            }),
        });
        let origin = self
            .history_entries
            .iter()
            .find(|entry| entry.id == id)
            .filter(|_| self.preferences.remember_window)
            .map_or(CaptureOrigin::Unknown, |entry| CaptureOrigin::Named {
                title: entry.details.title.to_string(),
                app: entry.details.app.to_string(),
            });
        let database = self.history_database.clone();
        let backend = self.backend.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let path = app_core::cut_file_name(&source, cut.format);
                    let Some(file) = app_core::cut_recording(&source, size, cut, path, &control)
                        .map_err(|error| format!("Not saved: {error:#}"))?
                    else {
                        return Ok(None);
                    };
                    let listed = match &database {
                        Some(database) => app_core::record_saved_recording(
                            database,
                            &file.path,
                            file.width,
                            file.height,
                            file.bytes,
                        )
                        .map(|()| {
                            let library = app_core::HistoryLibrary::new(database.clone());
                            origin.record(&backend, &library, &file.path)
                        })
                        .map_err(|error| format!("{error:#}")),
                        None => Err("History storage is unavailable".to_owned()),
                    };
                    Ok::<_, String>(Some((file, listed)))
                })
                .await;
            this.update(cx, |this, cx| {
                this.cutting = None;
                if !this.quitting {
                    this.capture_status = match result {
                        Ok(Some((file, listed))) => {
                            this.refresh_history(None, cx);
                            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                            let facts = format!("{} · {}", clock(file.length), file_size(file.bytes));
                            match listed {
                                Ok(()) => format!("Saved {name} · {facts}"),
                                Err(error) => format!(
                                    "Saved {name} · {facts} · Not added to the library: {error}"
                                ),
                            }
                        }
                        Ok(None) => "Canceled · Nothing was saved".into(),
                        Err(error) => error,
                    };
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn cancel_cut(&mut self) {
        if let Some(cutting) = &self.cutting {
            cutting.control.discard();
        }
    }

    pub(super) fn cut_progress(&self) -> Option<(f32, bool)> {
        let cutting = self.cutting.as_ref()?;
        let done = cutting.control.recorded().unwrap_or_default().as_secs_f32();
        let share = done / cutting.length.as_secs_f32().max(0.1);
        Some(((share * 100.).min(100.), cutting.control.ended()))
    }
}
