//! Shotlet Cloud in the upload settings: signing in through the browser, the account, signing out.
use super::{library::file_size, settings::row, *};
use app_core::{CloudAccount, CloudSignIn, StorageTarget, UploadDestination};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
enum Account {
    #[default]
    Unknown,
    Known(CloudAccount),
    Failed(gpui::SharedString),
}

#[derive(Default)]
pub(crate) struct Cloud {
    account: Account,
    /// The running question to the server; replacing it drops the answer.
    loading: Option<gpui::Task<()>>,
    /// Set while the browser is open for a sign-in; ends the wait.
    sign_in: Option<Arc<AtomicBool>>,
}

impl Cloud {
    pub(crate) fn cancel_sign_in(&self) {
        if let Some(stop) = &self.sign_in {
            stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn sign_in_ended(&mut self) {
        self.sign_in = None;
    }
}

fn is_cloud(destination: &UploadDestination) -> bool {
    matches!(destination.storage_target(), Some(StorageTarget::Cloud {}))
}

impl CaptureWorkspace {
    pub(super) fn uses_cloud(&self) -> bool {
        self.upload_destination.as_ref().is_some_and(is_cloud)
    }

    fn signed_in_cloud(&self) -> Option<&UploadDestination> {
        self.upload_destination
            .as_ref()
            .filter(|destination| is_cloud(destination) && destination.credential_target().is_some())
    }

    /// Asks the server once, when the settings show the account.
    pub(crate) fn load_cloud_account(&mut self, cx: &mut Context<Self>) {
        let Some(destination) = self.signed_in_cloud().cloned().filter(|_| !self.quitting) else {
            self.cloud.account = Account::Unknown;
            self.cloud.loading = None;
            return;
        };
        self.cloud.loading = Some(cx.spawn(async move |this, cx| {
            let result =
                cx.background_spawn(async move { CloudAccount::load(&destination) }).await;
            this.update(cx, |this, cx| {
                this.cloud.loading = None;
                this.cloud.account = match result {
                    Ok(account) => Account::Known(account),
                    Err(error) => Account::Failed(format!("{error:#}").into()),
                };
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Opens the browser and waits in the background until it comes back.
    fn sign_in_to_cloud(&mut self, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        self.close_upload_forms();
        let sign_in = match CloudSignIn::start() {
            Ok(sign_in) => sign_in,
            Err(error) => {
                self.upload_status = format!("Destination not saved: {error:#}");
                cx.notify();
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        self.cloud.sign_in = Some(stop.clone());
        cx.open_url(sign_in.url());
        self.upload_status = "Waiting for the sign-in in your browser…".into();
        self.store_destination(
            move || {
                sign_in.finish(&|| {
                    anyhow::ensure!(!stop.load(Ordering::Relaxed), "The sign-in was canceled");
                    Ok(())
                })
            },
            cx,
        );
    }

    /// Ends the session and removes the destination that needs it.
    fn sign_out_of_cloud(&mut self, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        let Some(destination) = self.signed_in_cloud().cloned() else {
            return;
        };
        self.upload_config_loading = true;
        self.upload_profile_checked = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let ended = CloudAccount::sign_out(destination)?;
                    UploadDestination::forget_remembered()?;
                    anyhow::Ok(ended)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                this.upload_status = match result {
                    Ok(ended) => {
                        this.cloud.account = Account::Unknown;
                        this.cloud.loading = None;
                        this.upload_destination = None;
                        this.clear_upload_links();
                        this.close_upload_forms();
                        if ended {
                            "Signed out · Uploads disabled".into()
                        } else {
                            "Signed out · Uploads disabled · The cloud did not confirm it. End the session on its website too.".into()
                        }
                    }
                    Err(error) => format!("Could not sign out: {error:#}"),
                };
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_cloud(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.uploads_blocked();
        let signed_in = self.signed_in_cloud();
        let waiting = self.cloud.sign_in.is_some();
        let note: gpui::SharedString = match (&self.cloud.account, signed_in) {
            _ if waiting => "Waiting for the sign-in in your browser…".into(),
            (_, None) => {
                "Sign in and your uploads go to your own cloud storage. Everyone with the link can open an uploaded file.".into()
            }
            _ if self.cloud.loading.is_some() => "Loading account…".into(),
            (Account::Unknown, _) => "Signed in".into(),
            (Account::Failed(error), _) => error.clone(),
            (Account::Known(account), _) => match &account.plan {
                Some(plan) if account.can_upload => format!(
                    "{} · {plan} · {} of {} used",
                    account.email,
                    file_size(account.used_bytes),
                    file_size(account.quota_bytes)
                ),
                _ => format!("{} · No active plan, so nothing can be uploaded", account.email),
            }
            .into(),
        };
        let plans = signed_in
            .filter(|_| matches!(&self.cloud.account, Account::Known(known) if !known.can_upload))
            .map(|destination| format!("{}/plan", destination.origin()));
        // A session that ended on the server needs a new sign-in, not first a sign-out.
        let may_sign_in = signed_in.is_none() || matches!(self.cloud.account, Account::Failed(_));
        row(cx, "Shotlet Cloud", note).child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .when(waiting, |view| {
                    view.child(ui_button(
                        cx,
                        "cancel-cloud-sign-in",
                        "Cancel sign-in",
                        false,
                        false,
                        cx.listener(|this, _, _, _| this.cancel_sign_in()),
                    ))
                })
                .when(!waiting && may_sign_in, |view| {
                    view.child(ui_button(
                        cx,
                        "sign-in-cloud",
                        "Sign in with the browser…",
                        blocked,
                        self.upload_destination.is_none(),
                        cx.listener(|this, _, _, cx| this.sign_in_to_cloud(cx)),
                    ))
                })
                .children(plans.map(|page| {
                    ui_button(
                        cx,
                        "choose-cloud-plan",
                        "Choose a plan…",
                        false,
                        true,
                        cx.listener(move |_, _, _, cx| cx.open_url(&page)),
                    )
                }))
                .when(!waiting && signed_in.is_some(), |view| {
                    view.child(ui_button(
                        cx,
                        "sign-out-cloud",
                        "Sign out",
                        blocked,
                        false,
                        cx.listener(|this, _, _, cx| this.sign_out_of_cloud(cx)),
                    ))
                }),
        )
    }
}
