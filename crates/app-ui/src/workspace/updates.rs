//! Updates: a quiet check when the window first opens and at most once a day after that, also after a
//! capture without a window. A dialog once per new version, then only a hint in the status bar and tray. Never a download or restart nobody asked for.
use super::{settings::row, *};
use app_core::{AvailableUpdate, ReadyUpdate, UpdateChannel, UpdateOutcome, UpdateState};
use crate::ui::{Progress, TextView, WindowExt as _};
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

/// What reaches the settings file, the network and the login entry. Tests put their own here.
#[derive(Clone, Copy)]
struct Source {
    started: fn() -> anyhow::Result<Option<UpdateOutcome>>,
    load: fn() -> UpdateState,
    check: fn(UpdateChannel) -> anyhow::Result<Option<AvailableUpdate>>,
    checked: fn() -> anyhow::Result<UpdateState>,
}

impl Default for Source {
    fn default() -> Self {
        Self {
            started: || {
                let outcome = UpdateState::started();
                // Not earlier: a version that never gets here may be replaced by the old one.
                #[cfg(target_os = "windows")]
                CaptureWorkspace::migrate_autostart();
                outcome
            },
            load: UpdateState::load,
            check: app_core::check_for_update,
            checked: || UpdateState::change(UpdateState::checked),
        }
    }
}

#[derive(Default)]
pub(crate) struct Updates {
    /// Off in tests and tools: no settings file, no network.
    live: bool,
    /// Off in a development build, which is always older than what it would find.
    automatic: bool,
    source: Source,
    state: UpdateState,
    /// `state` has been read from its file.
    loaded: bool,
    phase: Phase,
    offer: Option<AvailableUpdate>,
    /// Found something new: the next frame opens the dialog, unless work is running.
    announce: bool,
    dialog: Option<gpui::WeakEntity<UpdateDialog>>,
    outcome: Option<UpdateOutcome>,
    cancel: Option<Arc<AtomicBool>>,
    window: Option<gpui::WindowId>,
}

/// Exists only while the dialog is open.
struct UpdateDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    notes: gpui::SharedString,
    _owner_changed: gpui::Subscription,
}

impl Updates {
    pub(crate) fn new(live: bool) -> Self {
        Self {
            live,
            automatic: live && !cfg!(debug_assertions),
            ..Default::default()
        }
    }

    /// Found a new version that is not being installed yet.
    pub(crate) fn waiting(&self) -> bool {
        self.offer.is_some() && matches!(self.phase, Phase::Available | Phase::Ready(_) | Phase::Failed(_))
    }

    /// The next frame of the window shows what was found.
    pub(crate) fn announce_again(&mut self) {
        self.announce = self.waiting();
    }
}

impl CaptureWorkspace {
    /// Called while rendering, so the first call proves that this version works.
    pub(super) fn updates_on_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.announce_update(window, cx);
        let id = window.window_handle().window_id();
        if !self.updates.live || self.updates.window == Some(id) {
            return;
        }
        let first = self.updates.window.replace(id).is_none();
        let source = self.updates.source;
        cx.spawn(async move |this, cx| {
            let (outcome, state) = cx
                .background_spawn(async move {
                    let outcome = if first { (source.started)() } else { Ok(None) };
                    (outcome, (source.load)())
                })
                .await;
            this.update(cx, |this, cx| {
                match outcome {
                    Ok(None) => {}
                    Ok(outcome) => this.updates.outcome = outcome,
                    Err(error) => tracing::warn!(%error, "update state could not be saved"),
                }
                // Found after a capture: opening the window shows it instead of asking again.
                let due = state.is_due(first && !this.updates.waiting());
                this.updates.state = state;
                this.updates.loaded = true;
                if due && this.updates.automatic {
                    this.check_for_updates(false, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The daily check of a program that stays in the tray. A capture is an occasion that needs no timer.
    pub(crate) fn check_for_updates_after_capture(&mut self, cx: &mut Context<Self>) {
        if !self.updates.automatic || self.update_busy() || self.quitting {
            return;
        }
        if self.updates.loaded {
            if self.updates.state.is_due(false) {
                self.check_for_updates(false, cx);
            }
            return;
        }
        self.updates.loaded = true;
        let load = self.updates.source.load;
        cx.spawn(async move |this, cx| {
            let state = cx.background_spawn(async move { load() }).await;
            this.update(cx, |this, cx| {
                // A window that opened meanwhile has read it too and checks on its own.
                if this.updates.window.is_none() {
                    this.updates.state = state;
                    this.check_for_updates_after_capture(cx);
                }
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
        let channel = self.updates.state.channel();
        let source = self.updates.source;
        self.updates.phase = Phase::Checking;
        cx.spawn(async move |this, cx| {
            let (found, state) = cx
                .background_spawn(async move {
                    let found = (source.check)(channel);
                    // A failed check counts too, so being offline does not mean asking all day.
                    let state = (source.checked)();
                    (found, state)
                })
                .await;
            this.update(cx, |this, cx| {
                match state {
                    Ok(state) => this.updates.state = state,
                    // Otherwise every capture would ask again.
                    Err(_) => this.updates.state.checked(),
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
                let known = self.updates.state.skipped.as_ref() == Some(&offer.version)
                    || matches!(&self.updates.outcome, Some(UpdateOutcome::RolledBack(version)) if *version == offer.version);
                self.updates.announce = asked || !known;
                let ready = offer.ready().cloned();
                self.updates.offer = Some(offer);
                ready.map_or(Phase::Available, Phase::Ready)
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
                // With the dialog closed the user went on working; the status bar offers the restart.
                if this.update_dialog_open() {
                    this.restart_to_update(cx);
                }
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
            || self.saving_cut()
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

    fn update_dialog_open(&self) -> bool {
        self.updates.dialog.as_ref().is_some_and(|dialog| dialog.upgrade().is_some())
    }

    fn announce_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.updates.announce || self.settings_loading {
            return;
        }
        self.updates.announce = false;
        if self.update_must_wait() {
            return;
        }
        let entity = cx.entity();
        window.defer(cx, move |window, cx| {
            if !window.has_active_dialog(cx) {
                entity.update(cx, |this, cx| this.show_update(window, cx));
            }
        });
    }

    fn show_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offer) = &self.updates.offer else {
            return;
        };
        if self.update_dialog_open() {
            return;
        }
        let title = format!("Version {} is available", offer.version);
        let notes = if offer.notes.trim().is_empty() {
            "This release has no description.".into()
        } else {
            offer.notes.clone().into()
        };
        let owner = cx.entity();
        let content = cx.new(|cx| UpdateDialog {
            owner: owner.downgrade(),
            notes,
            _owner_changed: cx.observe(&owner, |_, _, cx| cx.notify()),
        });
        self.updates.dialog = Some(content.downgrade());
        let owner = owner.downgrade();
        window.open_dialog(cx, move |dialog, _, _| {
            let owner = owner.clone();
            dialog
                .title(tr(title.clone()))
                .w(px(560.))
                .on_close(move |_, _, cx| {
                    owner.update(cx, |this, cx| this.update_dismissed(cx)).ok();
                })
                .child(content.clone())
        });
    }

    /// The dialog does not come back by itself for this version; the status bar keeps the hint.
    fn update_dismissed(&mut self, cx: &mut Context<Self>) {
        self.updates.dialog = None;
        if matches!(self.updates.phase, Phase::Failed(_)) && self.updates.offer.is_some() {
            self.updates.phase = Phase::Available;
        }
        let version = self.updates.offer.as_ref().map(|offer| offer.version.clone());
        if version.is_some() && self.updates.state.skipped != version {
            self.change_update_state(cx, move |state| state.skipped = version);
        }
        cx.notify();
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

    /// The buttons that fit the current step of the dialog.
    fn update_actions(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let close = |id, label: &str, cx: &mut Context<Self>| {
            Button::new(id).label(tr(label.to_owned())).on_click(cx.listener(|this, _, window, cx| {
                this.update_dismissed(cx);
                window.close_dialog(cx);
            }))
        };
        match &self.updates.phase {
            Phase::Available | Phase::Failed(_) => {
                let direct = self
                    .updates
                    .offer
                    .as_ref()
                    .is_some_and(|offer| offer.can_install().is_ok());
                let label = match &self.updates.phase {
                    _ if !direct => "Open download page",
                    Phase::Failed(_) => "Try again",
                    _ => "Update now",
                };
                vec![
                    close("update-later", "Later", cx),
                    Button::new("update-now")
                        .primary()
                        .label(tr(label))
                        .on_click(cx.listener(|this, _, _, cx| this.download_update(cx))),
                ]
            }
            Phase::Downloading(_) => vec![
                Button::new("update-cancel")
                    .label(tr("Cancel"))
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
                close("update-hide", "Continue in the background", cx),
            ],
            Phase::Ready(_) | Phase::Restarting => vec![
                close("update-later", "Later", cx),
                Button::new("update-restart")
                    .primary()
                    .label(tr("Restart now"))
                    .disabled(
                        self.update_must_wait() || matches!(self.updates.phase, Phase::Restarting),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.restart_to_update(cx))),
            ],
            Phase::Idle | Phase::UpToDate | Phase::Checking => {
                vec![close("update-later", "Close", cx)]
            }
        }
    }

    /// Short texts beside the version in the status bar.
    pub(super) fn render_update_hints(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let color = cx.theme().colors.primary;
        let hint = |id, text: String, tooltip: String| {
            Button::new(id)
                .ghost()
                .xsmall()
                .accessibility_label(tr(text.clone()))
                .tooltip(tr(tooltip))
                .child(div().text_color(color).child(tr(text)))
        };
        let mut hints = Vec::new();
        if let Some(outcome) = &self.updates.outcome {
            let (text, tooltip) = match outcome {
                UpdateOutcome::Installed(version) => {
                    ("Updated".into(), format!("Updated to version {version}. Click to hide."))
                }
                UpdateOutcome::RolledBack(version) => (
                    format!("Update to {version} undone"),
                    format!("Version {version} did not work here, so the previous version was kept. Click to hide."),
                ),
                UpdateOutcome::Blocked(version) => (
                    format!("Update to {version} postponed"),
                    format!("Version {version} could not be installed because its file was blocked or changed. The previous version was kept, please try again. Click to hide."),
                ),
            };
            hints.push(hint("update-outcome", text, tooltip).on_click(cx.listener(
                |this, _, _, cx| {
                    this.updates.outcome = None;
                    cx.notify();
                },
            )));
        }
        let text = match &self.updates.phase {
            _ if self.updates.offer.is_none() => None,
            Phase::Idle | Phase::Checking | Phase::UpToDate => None,
            Phase::Available => Some("Update available".into()),
            Phase::Downloading(progress) => Some(format!(
                "Downloading update… {} %",
                progress.prepared * 100 / progress.total.max(1)
            )),
            Phase::Ready(_) => Some("Restart to update".into()),
            Phase::Restarting => Some("Restarting…".into()),
            Phase::Failed(_) => Some("Update failed".into()),
        };
        if let Some(text) = text {
            hints.push(
                hint("update-hint", text, self.update_text().unwrap_or_default())
                    .on_click(cx.listener(|this, _, window, cx| this.show_update(window, cx))),
            );
        }
        hints
    }

    pub(super) fn render_update_status(&self, cx: &mut Context<Self>) -> gpui::Div {
        if app_core::from_store() {
            let text = format!("Installed: {}. The Microsoft Store updates this copy.", app_core::version());
            return row(cx, "Version", text);
        }
        row(
            cx,
            "Version",
            format!(
                "Installed: {}. {}",
                app_core::version(),
                self.update_text().unwrap_or_default()
            ),
        )
        .when(self.updates.offer.is_some(), |row| {
            row.child(
                Button::new("update-show")
                    .small()
                    .primary()
                    .label(tr("Show update"))
                    .on_click(cx.listener(|this, _, window, cx| this.show_update(window, cx))),
            )
        })
        .child(
            Button::new("update-check")
                .small()
                .label(tr("Check now"))
                .disabled(self.update_busy() || !self.updates.live)
                .on_click(cx.listener(|this, _, _, cx| this.check_for_updates(true, cx))),
        )
    }

    pub(super) fn render_update_automatic(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Check automatically",
            "Asks GitHub when the window first opens or after a capture, then at most once a day. Nothing is downloaded or installed without you.",
        )
        .child(
            Switch::new("update-automatic")
                .checked(self.updates.state.automatic)
                .accessibility_label(tr("Check for updates automatically"))
                .on_change(cx.listener(|this, on: &bool, _, cx| {
                    let on = *on;
                    this.change_update_state(cx, move |state| state.automatic = on)
                })),
        )
    }

    pub(super) fn render_update_nightlies(&self, cx: &mut Context<Self>) -> gpui::Div {
        row(
            cx,
            "Nightly builds",
            "Also offer the newest state of development, up to once a day. Nobody has tried these builds before you. After switching this off, you stay on the installed build until a newer regular version appears.",
        )
        .child(
            Switch::new("update-nightlies")
                .checked(self.updates.state.channel() == UpdateChannel::Nightly)
                .accessibility_label(tr("Offer nightly builds"))
                .on_change(cx.listener(|this, on: &bool, _, cx| {
                    let on = *on;
                    this.change_update_state(cx, move |state| state.set_nightlies(on))
                })),
        )
    }
}

impl Render for UpdateDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let parts = self.owner.update(cx, |app, cx| {
            let percent = match &app.updates.phase {
                Phase::Downloading(progress) => {
                    Some(progress.prepared as f32 * 100. / progress.total.max(1) as f32)
                }
                _ => None,
            };
            let text = match &app.updates.phase {
                Phase::Available => format!("Installed: {}", app_core::version()),
                _ => app.update_text().unwrap_or_default(),
            };
            let page = app.updates.offer.as_ref().map(AvailableUpdate::page);
            (percent, text, page, app.update_actions(cx))
        });
        let Ok((percent, text, page, actions)) = parts else {
            return div();
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .id("update-status")
                    .test_support()
                    .aria_label(tr(text.clone()))
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr(text)),
            )
            .children(percent.map(|percent| Progress::new("update-progress").value(percent)))
            .child(
                div()
                    .id("update-notes")
                    .test_support()
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .text_sm()
                    .child(
                        // The text comes from the network: no images, and only web links.
                        TextView::markdown("update-notes-text", self.notes.clone())
                            .image_source(|_| gpui::ImageSource::Custom(Arc::new(|_, _| None)))
                            .on_link_click(|url, _, _, cx| {
                                if is_web_link(url) {
                                    cx.open_url(url);
                                }
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .children(page.map(|page| {
                        Button::new("update-page")
                            .ghost()
                            .label(tr("Release page"))
                            .on_click(move |_, _, cx| cx.open_url(&page))
                    }))
                    .child(div().flex_1())
                    .children(actions),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn an_update_opens_one_dialog_and_then_stays_in_the_status_bar(cx: &mut gpui::TestAppContext) {
        use crate::ui::test::TestWindowExt as _;
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, _| {
                this.output_directory = Some(std::env::temp_dir());
                this.settings_loading = false;
            })
            .unwrap();
        let notes = "## New\n\n- **Faster** `capture`\n\n![x](https://example.com/x.png)";
        let offer = |version| AvailableUpdate::synthetic(version, notes);
        // The hint in the status bar, and whether the dialog is open.
        let shown = |cx: &mut gpui::TestAppContext| {
            cx.run_until_parked();
            cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
            cx.run_until_parked();
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                let hint = window
                    .try_find("update-hint")
                    .and_then(|found| found.label().map(str::to_owned));
                (hint, window.has_active_dialog(cx))
            })
            .unwrap()
        };
        let checked = |found, asked, cx: &mut gpui::TestAppContext| {
            handle
                .update(cx, |this, _, cx| this.update_checked(found, asked, cx))
                .unwrap();
        };
        let click = |id: &'static str, cx: &mut gpui::TestAppContext| {
            cx.update_window(handle.into(), |_, window, cx| window.click(id, cx)).unwrap();
        };
        let available = Some("Update available".to_owned());
        assert_eq!(shown(cx), (None, false));
        checked(Err(anyhow::anyhow!("offline")), false, cx);
        assert_eq!(shown(cx), (None, false));
        checked(Ok(None), true, cx);
        assert_eq!(shown(cx), (None, false));

        checked(Ok(Some(offer("9.0.0"))), false, cx);
        assert_eq!(shown(cx), (available.clone(), true));
        click("update-later", cx);
        assert_eq!(shown(cx), (available.clone(), false));

        // The same version stays quiet, but the hint opens it again and so does asking.
        checked(Ok(Some(offer("9.0.0"))), false, cx);
        assert_eq!(shown(cx), (available.clone(), false));
        click("update-hint", cx);
        assert_eq!(shown(cx), (available.clone(), true));
        click("update-later", cx);
        checked(Ok(Some(offer("9.0.0"))), true, cx);
        assert_eq!(shown(cx), (available.clone(), true));
        click("update-later", cx);

        // Running work is neither covered by a dialog nor cut off by a restart.
        handle.update(cx, |this, _, _| this.capturing = true).unwrap();
        checked(Ok(Some(offer("9.0.1"))), false, cx);
        assert_eq!(shown(cx), (available.clone(), false));
        handle
            .update(cx, |this, _, _| {
                assert!(this.update_must_wait());
                this.capturing = false;
                assert!(!this.update_must_wait());
            })
            .unwrap();
        assert_eq!(shown(cx), (available, false));

        // Downloaded before the last quit: the dialog goes straight to the restart.
        checked(Ok(Some(AvailableUpdate::synthetic_ready("9.0.2", notes))), false, cx);
        assert_eq!(shown(cx), (Some("Restart to update".into()), true));
        cx.update_window(handle.into(), |_, window, _| {
            assert!(window.try_find("update-restart").is_some() && window.try_find("update-now").is_none());
        })
        .unwrap();
        click("update-later", cx);
        assert_eq!(shown(cx), (Some("Restart to update".into()), false));
        // The tray entry brings the dialog back.
        handle
            .update(cx, |this, _, cx| {
                assert!(this.updates.waiting());
                this.updates.announce_again();
                cx.notify();
            })
            .unwrap();
        assert!(shown(cx).1);
        click("update-later", cx);

        assert!(is_web_link("https://example.com"));
        assert!(!is_web_link("file:///C:/Windows/notepad.exe") && !is_web_link("ms-settings:"));
    }

    /// Nothing here reaches the settings file or the network.
    #[gpui::test]
    fn a_program_in_the_tray_asks_once_a_day_after_a_capture(cx: &mut gpui::TestAppContext) {
        use std::sync::atomic::AtomicUsize;
        static LOADS: AtomicUsize = AtomicUsize::new(0);
        static CHECKS: AtomicUsize = AtomicUsize::new(0);
        fn asked_today() -> UpdateState {
            let mut state = UpdateState::default();
            state.checked();
            state
        }
        let finds: Source = Source {
            started: || Ok(None),
            load: || {
                LOADS.fetch_add(1, Ordering::Relaxed);
                UpdateState::default()
            },
            check: |_| {
                CHECKS.fetch_add(1, Ordering::Relaxed);
                Ok(Some(AvailableUpdate::synthetic("9.0.0", "")))
            },
            checked: || Ok(asked_today()),
        };
        let program = |source, automatic, cx: &mut gpui::TestAppContext| {
            LOADS.store(0, Ordering::Relaxed);
            CHECKS.store(0, Ordering::Relaxed);
            cx.update(|cx| {
                crate::ui::init(cx);
                cx.new(|cx| {
                    let mut this = CaptureWorkspace::with_native_services(None, false, cx);
                    this.updates = Updates { live: true, automatic, source, ..Default::default() };
                    this
                })
            })
        };
        // How often the file was read and GitHub was asked after this many captures.
        let captured = |this: &gpui::Entity<CaptureWorkspace>, times, cx: &mut gpui::TestAppContext| {
            for _ in 0..times {
                this.update(cx, |this, cx| {
                    this.begin_capturing(cx);
                    this.finish_capturing(cx);
                });
                cx.run_until_parked();
            }
            (LOADS.load(Ordering::Relaxed), CHECKS.load(Ordering::Relaxed))
        };

        let tray = program(finds, true, cx);
        assert_eq!(captured(&tray, 1, cx), (1, 1));
        tray.read_with(cx, |this, _| {
            assert!(this.updates.waiting() && this.updates.announce && this.tray_menu().update);
        });
        assert_eq!(captured(&tray, 3, cx), (1, 1));
        // The next day.
        tray.update(cx, |this, _| this.updates.state = UpdateState::default());
        assert_eq!(captured(&tray, 2, cx), (1, 2));

        // Asked earlier today, before the program was started again.
        let source = Source {
            load: || {
                LOADS.fetch_add(1, Ordering::Relaxed);
                asked_today()
            },
            ..finds
        };
        let tray = program(source, true, cx);
        assert_eq!(captured(&tray, 3, cx), (1, 0));
        tray.read_with(cx, |this, _| assert!(!this.updates.waiting() && !this.tray_menu().update));

        // Offline and with a full disk, one attempt a day is enough as well.
        let source = Source {
            check: |_| {
                CHECKS.fetch_add(1, Ordering::Relaxed);
                anyhow::bail!("offline")
            },
            checked: || anyhow::bail!("disk full"),
            ..finds
        };
        let tray = program(source, true, cx);
        assert_eq!(captured(&tray, 3, cx), (1, 1));
        tray.read_with(cx, |this, _| assert!(!this.updates.waiting()));

        // Switched off by the user, and a development build.
        let source = Source {
            load: || {
                LOADS.fetch_add(1, Ordering::Relaxed);
                let mut state = UpdateState::default();
                state.automatic = false;
                state
            },
            ..finds
        };
        let tray = program(source, true, cx);
        assert_eq!(captured(&tray, 2, cx), (1, 0));
        let tray = program(finds, false, cx);
        assert_eq!(captured(&tray, 2, cx), (0, 0));
    }

    #[gpui::test]
    fn opening_the_window_shows_what_a_capture_found(cx: &mut gpui::TestAppContext) {
        use crate::ui::test::TestWindowExt as _;
        use std::sync::atomic::AtomicUsize;
        static CHECKS: AtomicUsize = AtomicUsize::new(0);
        let handle = crate::ui_tests::open_workspace(cx);
        handle
            .update(cx, |this, _, cx| {
                this.output_directory = Some(std::env::temp_dir());
                this.settings_loading = false;
                this.updates = Updates {
                    live: true,
                    automatic: true,
                    source: Source {
                        started: || Ok(None),
                        load: || {
                            let mut state = UpdateState::default();
                            state.checked();
                            state
                        },
                        check: |_| {
                            CHECKS.fetch_add(1, Ordering::Relaxed);
                            Ok(Some(AvailableUpdate::synthetic("9.0.0", "")))
                        },
                        checked: || {
                            let mut state = UpdateState::default();
                            state.checked();
                            Ok(state)
                        },
                    },
                    ..Default::default()
                };
                // As after a capture from the tray.
                this.updates.state.checked();
                this.updates.loaded = true;
                this.update_checked(Ok(Some(AvailableUpdate::synthetic("9.0.0", ""))), false, cx);
            })
            .unwrap();
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx)).unwrap();
        }
        cx.update_window(handle.into(), |_, window, cx| assert!(window.has_active_dialog(cx))).unwrap();
        assert_eq!(CHECKS.load(Ordering::Relaxed), 0);
    }
}
