//! Updates: a quiet check after a start and at most once a day after that, a banner when there
//! is something, and never a download or restart nobody asked for.
use super::{settings::row, *};
use app_core::{AvailableUpdate, ReadyUpdate, UpdateOutcome, UpdateState};
use gpui::component::{WindowExt as _, text::TextView};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

fn is_web_link(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading(app_core::UploadProgress),
    Ready(ReadyUpdate),
    /// Quitting so that the helper can replace the program.
    Restarting,
    Failed(String),
}

#[derive(Default)]
pub(crate) struct Updates {
    /// Off in tests and tools: no settings file, no network.
    live: bool,
    state: UpdateState,
    phase: Phase,
    offer: Option<AvailableUpdate>,
    /// Hidden until the next check, after Later or for a version declined before.
    quiet: bool,
    outcome: Option<UpdateOutcome>,
    cancel: Option<Arc<AtomicBool>>,
    window: Option<gpui::WindowId>,
}

impl Updates {
    pub(crate) fn new(live: bool) -> Self {
        Self {
            live,
            ..Default::default()
        }
    }
}

impl CaptureWorkspace {
    /// Called while rendering, so the first call proves that this version works.
    pub(super) fn updates_on_screen(&mut self, window: &Window, cx: &mut Context<Self>) {
        let id = window.window_handle().window_id();
        if !self.updates.live || self.updates.window == Some(id) {
            return;
        }
        let first = self.updates.window.replace(id).is_none();
        cx.spawn(async move |this, cx| {
            let (outcome, state) = cx
                .background_spawn(async move {
                    let outcome = if first { UpdateState::started() } else { Ok(None) };
                    // Not earlier: a version that never gets here may be replaced by the old one.
                    #[cfg(target_os = "windows")]
                    if first {
                        CaptureWorkspace::migrate_autostart();
                    }
                    (outcome, UpdateState::load())
                })
                .await;
            this.update(cx, |this, cx| {
                match outcome {
                    Ok(None) => {}
                    Ok(outcome) => this.updates.outcome = outcome,
                    Err(error) => tracing::warn!(%error, "update state could not be saved"),
                }
                let due = state.is_due(first);
                this.updates.state = state;
                // A development build is always older than what it would find.
                if due && !cfg!(debug_assertions) {
                    this.check_for_updates(false, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn update_busy(&self) -> bool {
        matches!(
            self.updates.phase,
            Phase::Checking | Phase::Downloading(_) | Phase::Ready(_) | Phase::Restarting
        )
    }

    pub(super) fn check_for_updates(&mut self, asked: bool, cx: &mut Context<Self>) {
        if self.update_busy() || self.quitting || !self.updates.live {
            return;
        }
        let previews = self.updates.state.previews();
        self.updates.phase = Phase::Checking;
        cx.spawn(async move |this, cx| {
            let (found, state) = cx
                .background_spawn(async move {
                    let found = app_core::check_for_update(previews);
                    // A failed check counts too, so being offline does not mean asking all day.
                    let state = UpdateState::change(UpdateState::checked);
                    (found, state)
                })
                .await;
            this.update(cx, |this, cx| {
                if let Ok(state) = state {
                    this.updates.state = state;
                }
                this.update_checked(found, asked, cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn update_checked(
        &mut self,
        found: anyhow::Result<Option<AvailableUpdate>>,
        asked: bool,
        cx: &mut Context<Self>,
    ) {
        self.updates.offer = None;
        self.updates.phase = match found {
            Ok(None) => Phase::UpToDate,
            Ok(Some(offer)) => {
                self.updates.quiet =
                    !asked && self.updates.state.skipped.as_ref() == Some(&offer.version);
                self.updates.offer = Some(offer);
                Phase::Available
            }
            // Nobody waits for an automatic check, so it fails silently.
            Err(error) if asked => Phase::Failed(format!("{error:#}")),
            Err(error) => {
                tracing::info!(%error, "automatic update check failed");
                Phase::Idle
            }
        };
        cx.notify();
    }

    fn download_update(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = self.updates.offer.clone() else {
            return;
        };
        if self.update_busy() || self.quitting {
            return;
        }
        if offer.can_install().is_err() {
            cx.open_url(&offer.page());
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.updates.cancel = Some(cancel.clone());
        self.updates.quiet = false;
        self.updates.phase = Phase::Downloading(Default::default());
        let (reporter, mut progress) = app_core::upload_progress_channel();
        let job = cx.background_spawn({
            let cancel = cancel.clone();
            async move { app_core::download_update(&offer, &cancel, &reporter) }
        });
        cx.spawn(async move |this, cx| {
            let mut shown = 0;
            while let Some(now) = progress.next().await {
                // One redraw per percent is enough.
                let percent = now.prepared * 100 / now.total.max(1);
                if percent == shown {
                    continue;
                }
                shown = percent;
                this.update(cx, |this, cx| {
                    if let Phase::Downloading(progress) = &mut this.updates.phase {
                        *progress = now;
                        cx.notify();
                    }
                })
                .ok();
            }
            let result = job.await;
            this.update(cx, |this, cx| {
                this.updates.cancel = None;
                this.updates.phase = match result {
                    Ok(ready) => Phase::Ready(ready),
                    Err(_) if cancel.load(Ordering::Relaxed) => Phase::Available,
                    Err(error) => Phase::Failed(format!("{error:#}")),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Unsaved or running work always goes first.
    fn update_must_wait(&self) -> bool {
        self.image_input_busy()
            || self.upload_cancel.is_some()
            || self.history_export_cancel.is_some()
            || self.tool_busy
    }

    fn restart_to_update(&mut self, cx: &mut Context<Self>) {
        if self.update_must_wait() {
            return;
        }
        let Phase::Ready(ready) = &self.updates.phase else {
            return;
        };
        let ready = ready.clone();
        self.updates.phase = Phase::Restarting;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { app_core::install_update(&ready) })
                .await;
            this.update(cx, |this, cx| match result {
                Ok(()) => cx.defer(close_application),
                Err(error) => {
                    this.updates.phase = Phase::Failed(format!("{error:#}"));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn skip_update(&mut self, cx: &mut Context<Self>) {
        self.updates.quiet = true;
        let version = self.updates.offer.as_ref().map(|offer| offer.version.clone());
        self.change_update_state(cx, move |state| state.skipped = version);
    }

    fn change_update_state(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut UpdateState) + Clone + Send + 'static,
    ) {
        change.clone()(&mut self.updates.state);
        cx.notify();
        if !self.updates.live {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { UpdateState::change(change) })
                .await;
            if let Err(error) = result {
                this.update(cx, |this, cx| {
                    this.settings_status = format!("Update settings were not saved: {error:#}");
                    cx.notify();
                })
                .ok();
            }
        })
        .detach();
    }

    fn show_update_notes(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = self.updates.offer.clone() else {
            return;
        };
        window.open_dialog(cx, move |dialog, _, _| {
            let page = offer.page();
            let notes = if offer.notes.trim().is_empty() {
                "This release has no description.".to_owned()
            } else {
                offer.notes.clone()
            };
            dialog
                .title(format!("What is new in {}", offer.version))
                .w(px(560.))
                .child(
                    div()
                        .id("update-notes")
                        .test_support()
                        .max_h(px(360.))
                        .overflow_y_scroll()
                        .text_sm()
                        .child(
                            // The text comes from the network: no images, and only web links.
                            TextView::markdown("update-notes-text", notes)
                                .image_source(|_| gpui::ImageSource::Custom(Arc::new(|_, _| None)))
                                .on_link_click(|url, _, _, cx| {
                                    if is_web_link(url) {
                                        cx.open_url(url);
                                    }
                                }),
                        ),
                )
                .child(
                    div().pt_3().child(
                        Button::new("update-page")
                            .small()
                            .label("Open release page")
                            .on_click(move |_, _, cx| cx.open_url(&page)),
                    ),
                )
        });
    }

    fn update_text(&self) -> Option<String> {
        let version = || {
            self.updates
                .offer
                .as_ref()
                .map_or("", |offer| offer.version.as_str())
        };
        Some(match &self.updates.phase {
            Phase::Idle => return None,
            Phase::Checking => "Looking for updates…".into(),
            Phase::UpToDate => "You have the newest version".into(),
            Phase::Available => format!("Version {} is available", version()),
            Phase::Downloading(progress) => format!(
                "Downloading version {}… {} %",
                version(),
                progress.prepared * 100 / progress.total.max(1)
            ),
            Phase::Ready(_) if self.update_must_wait() => {
                format!("Version {} is ready. Finish your current work first.", version())
            }
            Phase::Ready(_) => format!("Version {} is ready", version()),
            Phase::Restarting => "Restarting…".into(),
            Phase::Failed(reason) => format!("Update failed: {reason}"),
        })
    }

    /// The buttons that fit the current step, in the banner and on the settings page.
    fn update_actions(&self, page: bool, cx: &mut Context<Self>) -> Vec<Button> {
        // Both places can be on screen in turn, never together; ids still differ for tests.
        let id = |name: &'static str| (name, usize::from(page));
        let button = |name, label: &str| Button::new(id(name)).small().label(label.to_owned());
        let mut actions = Vec::new();
        match &self.updates.phase {
            Phase::Idle | Phase::UpToDate | Phase::Checking => {}
            Phase::Available => {
                let direct = self
                    .updates
                    .offer
                    .as_ref()
                    .is_some_and(|offer| offer.can_install().is_ok());
                actions.push(button("update-notes-button", "What is new").on_click(
                    cx.listener(|this, _, window, cx| this.show_update_notes(window, cx)),
                ));
                if !page {
                    actions.push(
                        button("update-later", "Later")
                            .on_click(cx.listener(|this, _, _, cx| this.skip_update(cx))),
                    );
                }
                actions.push(
                    button("update-download", if direct { "Download" } else { "Open download page" })
                        .primary()
                        .on_click(cx.listener(|this, _, _, cx| this.download_update(cx))),
                );
            }
            Phase::Downloading(_) => actions.push(
                button("update-cancel", "Cancel")
                    .disabled(
                        self.updates
                            .cancel
                            .as_ref()
                            .is_none_or(|cancel| cancel.load(Ordering::Relaxed)),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(cancel) = &this.updates.cancel {
                            cancel.store(true, Ordering::Relaxed);
                            cx.notify();
                        }
                    })),
            ),
            Phase::Ready(_) | Phase::Restarting => actions.push(
                button("update-restart", "Restart and update")
                    .primary()
                    .disabled(
                        self.update_must_wait() || matches!(self.updates.phase, Phase::Restarting),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx))),
            ),
            Phase::Failed(_) => {
                if self.updates.offer.is_some() {
                    actions.push(button("update-page-button", "Open release page").on_click(
                        cx.listener(|this, _, _, cx| {
                            if let Some(offer) = &this.updates.offer {
                                cx.open_url(&offer.page());
                            }
                        }),
                    ));
                }
                if !page {
                    actions.push(button("update-dismiss", "Close").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.updates.phase = Phase::Idle;
                            cx.notify();
                        },
                    )));
                }
            }
        }
        actions
    }

    pub(super) fn render_update_banners(
        &self,
        banner: impl Fn() -> gpui::Div,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::Div> {
        let mut banners = Vec::new();
        if let Some(outcome) = &self.updates.outcome {
            let text = match outcome {
                UpdateOutcome::Installed(version) => format!("Updated to version {version}"),
                UpdateOutcome::RolledBack(version) => format!(
                    "Version {version} did not work here, so the previous version was kept"
                ),
            };
            banners.push(
                banner().child(div().flex_1().child(text)).child(
                    Button::new("update-outcome-close")
                        .small()
                        .label("Close")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.updates.outcome = None;
                            cx.notify();
                        })),
                ),
            );
        }
        let visible = match &self.updates.phase {
            Phase::Idle | Phase::Checking | Phase::UpToDate => false,
            Phase::Available => !self.updates.quiet,
            _ => true,
        };
        if visible && let Some(text) = self.update_text() {
            banners.push(
                banner()
                    .child(
                        div()
                            .id("update-banner")
                            .test_support()
                            .aria_label(text.clone())
                            .flex_1()
                            .child(text),
                    )
                    .children(self.update_actions(false, cx)),
            );
        }
        banners
    }

    pub(super) fn render_update_status(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Updates",
            format!(
                "Installed: {}. {}",
                app_core::version(),
                self.update_text().unwrap_or_default()
            ),
        )
        .children(self.update_actions(true, cx))
        .child(
            Button::new("update-check")
                .small()
                .label("Check now")
                .disabled(self.update_busy() || !self.updates.live)
                .on_click(cx.listener(|this, _, _, cx| this.check_for_updates(true, cx))),
        )
    }

    pub(super) fn render_update_automatic(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Check automatically",
            "Asks GitHub when the app starts, then at most once a day. Nothing is downloaded or installed without you.",
        )
        .child(
            Switch::new("update-automatic")
                .checked(self.updates.state.automatic)
                .accessibility_label("Check for updates automatically")
                .on_change(cx.listener(|this, on: &bool, _, cx| {
                    let on = *on;
                    this.change_update_state(cx, move |state| state.automatic = on)
                })),
        )
    }

    pub(super) fn render_update_previews(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Preview versions",
            "Also offer alpha and beta versions. They come earlier and break more often.",
        )
        .child(
            Switch::new("update-previews")
                .checked(self.updates.state.previews())
                .accessibility_label("Offer preview versions")
                .on_change(cx.listener(|this, on: &bool, _, cx| {
                    let on = *on;
                    this.change_update_state(cx, move |state| state.set_previews(on))
                })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn updates_are_offered_quietly_and_wait_for_work(cx: &mut gpui::TestAppContext) {
        let handle = crate::ui_tests::open_workspace(cx);
        let offer = || AvailableUpdate::synthetic("9.0.0", "Faster");
        let banner = |cx: &mut gpui::TestAppContext| {
            use gpui::test::TestWindowExt as _;
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window
                    .try_find("update-banner")
                    .and_then(|found| found.label().map(str::to_owned))
            })
            .unwrap()
        };
        let checked = |found, asked, cx: &mut gpui::TestAppContext| {
            handle
                .update(cx, |this, _, cx| this.update_checked(found, asked, cx))
                .unwrap();
        };
        assert_eq!(banner(cx), None);
        checked(Err(anyhow::anyhow!("offline")), false, cx);
        assert_eq!(banner(cx), None);
        checked(Err(anyhow::anyhow!("offline")), true, cx);
        assert!(banner(cx).unwrap().contains("offline"));
        checked(Ok(None), true, cx);
        assert_eq!(banner(cx), None);
        checked(Ok(Some(offer())), false, cx);
        assert_eq!(banner(cx).as_deref(), Some("Version 9.0.0 is available"));

        // Later keeps automatic checks quiet, asking shows it again.
        cx.update_window(handle.into(), |_, window, cx| {
            use gpui::test::TestWindowExt as _;
            window.click(("update-later", 0usize), cx)
        })
        .unwrap();
        assert_eq!(banner(cx), None);
        checked(Ok(Some(offer())), false, cx);
        assert_eq!(banner(cx), None);
        checked(Ok(Some(offer())), true, cx);
        assert!(banner(cx).is_some());

        // The notes are formatted, and the text from the network opens nothing but web pages.
        let notes = "## New\n\n- **Faster** `capture`\n\n![x](https://example.com/x.png)";
        checked(
            Ok(Some(AvailableUpdate::synthetic("9.0.0", notes))),
            true,
            cx,
        );
        cx.update_window(handle.into(), |_, window, cx| {
            use gpui::test::TestWindowExt as _;
            window.render_frame(cx);
            window.click(("update-notes-button", 0usize), cx);
            window.render_frame(cx);
            assert!(window.try_find("update-notes").is_some());
            window.close_dialog(cx);
        })
        .unwrap();
        assert!(is_web_link("https://example.com"));
        assert!(!is_web_link("file:///C:/Windows/notepad.exe") && !is_web_link("ms-settings:"));

        // Running work is never cut off by a restart.
        handle
            .update(cx, |this, _, _| {
                this.output_directory = Some(std::env::temp_dir());
                this.settings_loading = false;
                assert!(!this.update_must_wait());
                this.capturing = true;
                assert!(this.update_must_wait());
            })
            .unwrap();
    }
}
