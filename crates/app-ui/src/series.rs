//! Screenshots of one area at a fixed interval. One picture is in memory at a time, and between
//! two of them only a timer waits.
use super::screen_jobs::{bar_options, desktop_area};
use super::*;
use std::time::{Duration, Instant};

pub(super) struct Series {
    job: CaptureJob,
    files: output_queue::SeriesFiles,
    topology: u64,
    every: Duration,
    wanted: u16,
    taken: u16,
    last: Option<PathBuf>,
    /// Ends after the picture that is being taken.
    stop: bool,
    /// The wait for the next picture; dropping it ends the wait.
    wait: Option<gpui::Task<()>>,
    bar: Option<WindowHandle<SeriesBar>>,
}

impl CaptureWorkspace {
    pub(super) fn start_series(
        &mut self,
        source: CapturedImage,
        region: app_core::PixelRegion,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = desktop_area(&source, region) {
            self.close_overlays(cx);
            self.screen_job_failed("Series not started", error, cx);
            return;
        }
        self.note_selection(&source, region);
        self.remember_region(
            app_core::RememberedRegion::from_snapshot(&source, region).ok(),
            cx,
        );
        let ready = self.begin_screen_job(cx);
        let choice = self.preferences.series;
        self.series = Some(Series {
            job: CaptureJob::Region {
                display_id: source.display_id.clone(),
                x: region.x as i32,
                y: region.y as i32,
                width: region.width,
                height: region.height,
            },
            files: self.series_files(),
            topology: self.topology_generation,
            every: Duration::from_secs(choice.interval_seconds.into()),
            wanted: choice.count,
            taken: 0,
            last: None,
            stop: false,
            wait: None,
            bar: None,
        });
        self.follow_fullscreen(cx);
        self.capture_status = "Series is running…".into();
        self.open_series_bar(&source, region, cx);
        // The frozen display is not needed any more.
        drop(source);
        self.take_series_picture(Box::new(ready), cx);
        cx.notify();
    }

    fn take_series_picture(
        &mut self,
        ready: Box<dyn FnOnce() -> Result<(), String> + Send>,
        cx: &mut Context<Self>,
    ) {
        let Some(series) = &mut self.series else {
            return;
        };
        series.wait = None;
        if series.topology != self.topology_generation {
            self.finish_series(Some("The displays changed".into()), cx);
            return;
        }
        let (job, files) = (series.job.clone(), series.files.clone());
        let started = Instant::now();
        let cancel = self
            .native_capture_cancel
            .clone()
            .expect("the series is a running capture");
        let backend = self
            .with_pointer_choice(self.backend.clone())
            .with_cancellation(cancel.clone());
        let style = self.preferences.style;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    ready()?;
                    let shot = backend
                        .capture_batch(vec![job])
                        .map_err(|error| error.to_string())?
                        .pop()
                        .ok_or("no capture produced")?;
                    files.save(automatic_style(shot, style))
                })
                .await;
            this.update(cx, |this, cx| {
                let Some(series) = &mut this.series else {
                    return;
                };
                let error = match result {
                    Ok(path) => {
                        series.taken += 1;
                        series.last = Some(path);
                        None
                    }
                    // Quitting cancels the picture; the ones before are complete.
                    Err(_) if cancel.check().is_err() => {
                        series.stop = true;
                        None
                    }
                    Err(error) => Some(error),
                };
                if error.is_some() || series.stop || series.taken >= series.wanted {
                    this.finish_series(error, cx);
                    return;
                }
                let text = series.progress();
                let left = series.every.saturating_sub(started.elapsed());
                series.wait = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(left).await;
                    this.update(cx, |this, cx| {
                        this.take_series_picture(Box::new(|| Ok(())), cx)
                    })
                    .ok();
                }));
                this.show_series_progress(text, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Returns whether a series was running.
    pub(super) fn end_series(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(series) = &mut self.series else {
            return false;
        };
        series.stop = true;
        if series.wait.take().is_some() {
            self.finish_series(None, cx);
        }
        true
    }

    /// For quitting: everything taken so far is saved, and no message is needed.
    pub(super) fn drop_series(&mut self, cx: &mut Context<Self>) {
        if let Some(series) = &mut self.series {
            series.stop = true;
            if series.wait.take().is_some() {
                self.close_series(cx);
            }
        }
    }

    fn close_series(&mut self, cx: &mut Context<Self>) -> Option<Series> {
        let series = self.series.take()?;
        self.follow_fullscreen(cx);
        if let Some(window) = series.bar {
            cx.defer(move |cx| {
                window
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            });
        }
        self.end_screen_job(cx);
        Some(series)
    }

    fn finish_series(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        let Some(series) = self.close_series(cx) else {
            return;
        };
        if !self.quitting {
            self.restore_control(cx);
            let count = match series.taken {
                1 => "1 screenshot saved".to_owned(),
                taken => format!("{taken} screenshots saved"),
            };
            self.capture_status = count.clone();
            if let Some(path) = series.last {
                self.show_file_message("Series finished", path, count.clone(), cx);
                self.refresh_history(None, cx);
            }
            if let Some(error) = error {
                self.screen_job_failed("Series ended early", format!("{count} · {error}"), cx);
            }
        }
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    fn show_series_progress(&self, text: String, cx: &mut Context<Self>) {
        let Some(bar) = self.series.as_ref().and_then(|series| series.bar) else {
            return;
        };
        cx.defer(move |cx| {
            bar.update(cx, |bar, _, cx| {
                bar.text = text;
                cx.notify();
            })
            .ok();
        });
    }

    fn open_series_bar(
        &mut self,
        source: &CapturedImage,
        region: app_core::PixelRegion,
        cx: &mut Context<Self>,
    ) {
        let (Some(series), Some(options)) = (&self.series, bar_options(source, region, 280., cx))
        else {
            return;
        };
        let text = series.progress();
        let owner = cx.entity().downgrade();
        cx.defer(move |cx| {
            let bar_owner = owner.clone();
            let opened = cx.open_kit_window(options, move |window, cx| {
                // It may lie inside the area when there is no other room.
                if !native_window(window).is_ok_and(|window| window.exclude_from_capture()) {
                    tracing::warn!("the series controls may be visible in the screenshots");
                }
                cx.new(|_| SeriesBar {
                    owner: bar_owner,
                    text,
                })
            });
            owner
                .update(cx, |this, cx| match (opened, &mut this.series) {
                    (Ok(window), Some(series)) => {
                        series.bar = Some(window);
                        let text = series.progress();
                        this.show_series_progress(text, cx);
                    }
                    (Ok(window), None) => cx.defer(move |cx| {
                        window
                            .update(cx, |_, window, _| window.remove_window())
                            .ok();
                    }),
                    (Err(error), _) => {
                        // Without its stop button a series must not go on.
                        tracing::warn!(%error, "could not show the series controls");
                        this.end_series(cx);
                    }
                })
                .ok();
        });
    }
}

impl Series {
    fn progress(&self) -> String {
        format!("{} of {} screenshots", self.taken, self.wanted)
    }
}

pub(super) struct SeriesBar {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    text: String,
}

impl Render for SeriesBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::ui::ActiveTheme as _;
        let colors = cx.theme().colors;
        div()
            .id("series-bar")
            .size_full()
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .bg(colors.background)
            .text_color(colors.foreground)
            .border_1()
            .border_color(colors.border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_sm()
                    .child(tr(self.text.clone())),
            )
            .child(workspace::ui_button(
                cx,
                "series-stop",
                "Stop",
                false,
                true,
                cx.listener(|this, _: &gpui::ClickEvent, _, cx| {
                    this.owner.update(cx, |this, cx| this.end_series(cx)).ok();
                }),
            ))
    }
}
