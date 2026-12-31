//! Setup of destinations that are not a plain HTTP host: S3 storage, FTP servers and the cloud.
use super::*;
use crate::ui::InputState;
use app_core::{DriveService, DriveSignIn, FtpProtocol, StorageTarget, UploadDestination};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StorageKind {
    S3,
    Ftp(FtpProtocol),
    Cloud,
    Drive(DriveService),
}

pub(crate) struct StorageForm {
    kind: StorageKind,
    inputs: Vec<gpui::Entity<InputState>>,
    /// Set while the browser is open for a sign-in; ends the wait.
    sign_in: Option<Arc<AtomicBool>>,
}

impl Drop for StorageForm {
    fn drop(&mut self) {
        if let Some(stop) = &self.sign_in {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

struct Field {
    id: &'static str,
    label: &'static str,
    example: &'static str,
    start: &'static str,
    secret: bool,
}

const fn field(id: &'static str, label: &'static str, example: &'static str) -> Field {
    Field {
        id,
        label,
        example,
        start: "",
        secret: false,
    }
}

const PUBLIC: Field = field(
    "storage-public",
    "Public address of the files",
    "https://files.example.com/",
);

const S3: [Field; 7] = [
    field("storage-endpoint", "Endpoint", "https://s3.eu-central-1.amazonaws.com"),
    Field {
        start: "auto",
        ..field("storage-region", "Server region", "eu-central-1")
    },
    field("storage-bucket", "Bucket", "screenshots"),
    field("storage-folder", "Folder (optional)", "shots"),
    PUBLIC,
    field("storage-user", "Access key ID", ""),
    Field {
        secret: true,
        ..field("storage-secret", "Secret access key", "")
    },
];

const FTP: [Field; 7] = [
    field("storage-host", "Server", "files.example.com"),
    field("storage-port", "Port", "21"),
    Field {
        start: "/",
        ..field("storage-folder", "Folder", "/public/shots")
    },
    PUBLIC,
    field("storage-user", "User name", ""),
    Field {
        secret: true,
        ..field("storage-secret", "Password", "")
    },
    field("storage-host-key", "Server key fingerprint", "SHA256:…"),
];

const CLOUD: [Field; 2] = [
    field("storage-cloud", "Cloud address", "https://cloud.example.com"),
    Field {
        secret: true,
        ..field("storage-secret", "Access token", "")
    },
];

/// The app registration of a published build, so that its users need none of their own.
const fn built_in(value: Option<&'static str>) -> &'static str {
    match value {
        Some(value) => value,
        None => "",
    }
}

const fn client(start: &'static str) -> Field {
    Field { start, ..field("storage-client", "Client ID of your app", "") }
}

const GOOGLE: [Field; 2] = [
    client(built_in(option_env!("SHOTLET_GOOGLE_CLIENT_ID"))),
    Field {
        secret: true,
        start: built_in(option_env!("SHOTLET_GOOGLE_CLIENT_SECRET")),
        ..field("storage-secret", "Client secret (if Google shows one)", "")
    },
];
const ONEDRIVE: [Field; 1] = [client(built_in(option_env!("SHOTLET_ONEDRIVE_CLIENT_ID")))];
/// The key names the app and is no secret; a fork builds with its own.
const DROPBOX: [Field; 1] = [client(match option_env!("SHOTLET_DROPBOX_CLIENT_ID") {
    Some(own) => own,
    None => "qrr6akac2nnz137",
})];

/// Shown while the build has no registration of its own.
fn registration(service: DriveService) -> (&'static str, &'static str) {
    match service {
        DriveService::GoogleDrive => (
            "Create a client of the type “Desktop app” in the Google Cloud console and turn on the Google Drive API there.",
            "https://console.cloud.google.com/apis/credentials",
        ),
        DriveService::OneDrive => (
            "Register an app for personal and work accounts in Microsoft Entra, allow public client flows, and add this redirect address under “Mobile and desktop applications”:",
            "https://entra.microsoft.com/#view/Microsoft_AAD_RegisteredApps/ApplicationsListBlade",
        ),
        DriveService::Dropbox => (
            "Create an app in the Dropbox App Console, allow public clients, files.content.write and sharing.write, and add this redirect address:",
            "https://www.dropbox.com/developers/apps",
        ),
    }
}

impl StorageKind {
    /// What the form shows when it opens.
    pub(super) const FIRST: Self = Self::Drive(DriveService::OFFERED[0]);

    fn fields(self) -> &'static [Field] {
        match self {
            Self::S3 => &S3,
            Self::Ftp(FtpProtocol::Sftp) => &FTP,
            Self::Ftp(_) => &FTP[..6],
            Self::Cloud => &CLOUD,
            Self::Drive(DriveService::GoogleDrive) => &GOOGLE,
            Self::Drive(DriveService::OneDrive) => &ONEDRIVE,
            Self::Drive(DriveService::Dropbox) => &DROPBOX,
        }
    }
}

fn folder_address(value: &str) -> String {
    if value.is_empty() || value.ends_with('/') {
        value.into()
    } else {
        format!("{value}/")
    }
}

/// Checks the entries, keeps the login in the system store and returns the finished destination.
/// Runs in the background; nothing is contacted.
fn build(kind: StorageKind, values: &[String]) -> anyhow::Result<UploadDestination> {
    use anyhow::Context as _;
    let value = |index: usize| values[index].trim();
    if kind == StorageKind::Cloud {
        return UploadDestination::cloud(value(0))?.attach_credential(
            "cloud".into(),
            app_core::UploadAuthentication::Bearer,
            String::new(),
            value(1).to_owned(),
        );
    }
    let (target, user, secret) = match kind {
        StorageKind::S3 => (
            StorageTarget::S3 {
                endpoint: value(0).trim_end_matches('/').into(),
                region: value(1).into(),
                bucket: value(2).into(),
                key_prefix: value(3).trim_matches('/').into(),
                public_base: folder_address(value(4)),
            },
            value(5),
            value(6),
        ),
        StorageKind::Ftp(protocol) => (
            StorageTarget::Ftp {
                protocol,
                host: value(0).to_ascii_lowercase(),
                port: if value(1).is_empty() {
                    protocol.default_port()
                } else {
                    value(1)
                        .parse()
                        .context("The port is a number from 1 to 65535")?
                },
                directory: format!("/{}", value(2).trim_matches('/')),
                public_base: folder_address(value(3)),
                host_key: values.get(6).map(|key| key.trim().into()),
            },
            value(4),
            // Spaces may belong to a password.
            values[5].as_str(),
        ),
        StorageKind::Cloud | StorageKind::Drive(_) => unreachable!("handled elsewhere"),
    };
    let destination = UploadDestination::storage(target.clone())?;
    let backend = app_core::storage_backend().context("This storage is not available here")?;
    (backend.store_login)(&target, user, secret)?;
    Ok(destination)
}

impl CaptureWorkspace {
    pub(crate) fn open_storage_form(
        &mut self,
        kind: Option<StorageKind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        self.close_upload_forms();
        self.storage_form = kind.map(|kind| StorageForm {
            kind,
            sign_in: None,
            inputs: kind
                .fields()
                .iter()
                .map(|field| {
                    cx.new(|cx| {
                        InputState::new(window, cx)
                            .default_value(field.start)
                            .placeholder(field.example)
                            .masked(field.secret)
                            .validate(|value, _| {
                                value.len() <= 2560 && !value.chars().any(char::is_control)
                            })
                    })
                })
                .collect(),
        });
        cx.notify();
    }

    pub(super) fn render_storage_form(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let form = self.storage_form.as_ref()?;
        let disabled = self.uploads_blocked();
        let protocols: &[_] = &[FtpProtocol::Ftps, FtpProtocol::Sftp, FtpProtocol::Ftp];
        let place = match form.kind {
            StorageKind::Drive(_) => 0,
            StorageKind::S3 => 1,
            StorageKind::Ftp(_) => 2,
            StorageKind::Cloud => 3,
        };
        let drive = match form.kind {
            StorageKind::Drive(service) => Some(service),
            _ => None,
        };
        let drive_label = match DriveService::OFFERED {
            [only] => only.label(),
            _ => "Cloud drive",
        };
        let signing_in = form.sign_in.is_some();
        let note = match form.kind {
            StorageKind::S3 => {
                "Works with Amazon S3, Cloudflare R2, MinIO and others. Every file gets a random name."
            }
            StorageKind::Ftp(FtpProtocol::Ftp) => {
                "FTP sends your password and files unencrypted. Use FTPS if the server offers it."
            }
            StorageKind::Ftp(_) => "Every file gets a random name.",
            StorageKind::Cloud => {
                "Links expire after the time your cloud allows. An expired token has to be entered again."
            }
            StorageKind::Drive(DriveService::GoogleDrive) => {
                "Everyone with the link can open an uploaded file. Shotlet only sees files it uploaded itself. Every file gets a random name."
            }
            StorageKind::Drive(_) => {
                "Everyone with the link can open an uploaded file. Files go into the folder “Shotlet” and get a random name."
            }
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .text_sm()
                .child(
                    RadioGroup::new("storage-kind")
                        .layout(gpui::Axis::Horizontal)
                        .children(
                            [drive_label, "S3 storage", "FTP server", "Shotlet Cloud"].map(tr),
                        )
                        .selected_index(Some(place))
                        .disabled(disabled)
                        .on_change(cx.listener(|this, index: &usize, window, cx| {
                            let kind = match *index {
                                0 => StorageKind::FIRST,
                                1 => StorageKind::S3,
                                2 => StorageKind::Ftp(FtpProtocol::Ftps),
                                _ => StorageKind::Cloud,
                            };
                            this.open_storage_form(Some(kind), window, cx);
                        })),
                )
                .when_some(drive.filter(|_| DriveService::OFFERED.len() > 1), |view, current| {
                    view.child(
                        RadioGroup::new("storage-drive")
                            .layout(gpui::Axis::Horizontal)
                            .children(DriveService::OFFERED.iter().map(|service| service.label()))
                            .selected_index(
                                DriveService::OFFERED.iter().position(|service| *service == current),
                            )
                            .disabled(disabled)
                            .on_change(cx.listener(|this, index: &usize, window, cx| {
                                let service = DriveService::OFFERED[*index];
                                this.open_storage_form(
                                    Some(StorageKind::Drive(service)),
                                    window,
                                    cx,
                                );
                            })),
                    )
                })
                .when_some(
                    match form.kind {
                        StorageKind::Ftp(protocol) => Some(protocol),
                        _ => None,
                    },
                    |view, current| {
                        view.child(tr("Connection")).child(
                            RadioGroup::new("storage-protocol")
                                .layout(gpui::Axis::Horizontal)
                                .children(protocols.iter().map(|protocol| tr(match protocol {
                                    FtpProtocol::Ftps => "FTPS (encrypted)",
                                    FtpProtocol::Sftp => "SFTP (SSH)",
                                    FtpProtocol::Ftp => "FTP (not encrypted)",
                                })))
                                .selected_index(
                                    protocols.iter().position(|protocol| *protocol == current),
                                )
                                .disabled(disabled)
                                .on_change(cx.listener(|this, index: &usize, window, cx| {
                                    let protocol = protocols[*index];
                                    this.open_storage_form(
                                        Some(StorageKind::Ftp(protocol)),
                                        window,
                                        cx,
                                    );
                                })),
                        )
                    },
                )
                // A registration that is part of the build is nothing to look at.
                .children(form.kind.fields().iter().zip(&form.inputs).filter(|(field, _)| drive.is_none() || field.start.is_empty()).map(|(field, input)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(190.)).flex_none().child(tr(field.label)))
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(input)
                                    .id(field.id)
                                    .aria_label(tr(field.label))
                                    .when(field.secret, |input| input.password().mask_toggle())
                                    .disabled(disabled),
                            ),
                        )
                }))
                .children(
                    drive
                        .filter(|_| form.kind.fields()[0].start.is_empty())
                        .map(|service| self.render_registration(service, cx)),
                )
                .child(hint(cx, note))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(ui_button(
                            cx,
                            "save-storage",
                            if drive.is_some() {
                                "Sign in with the browser…"
                            } else {
                                "Save destination"
                            },
                            disabled,
                            true,
                            cx.listener(|this, _, _, cx| this.save_storage_form(cx)),
                        ))
                        .when(signing_in, |row| {
                            row.child(ui_button(
                                cx,
                                "cancel-sign-in",
                                "Cancel sign-in",
                                false,
                                false,
                                cx.listener(|this, _, _, _| this.cancel_sign_in()),
                            ))
                        }),
                ),
        )
    }

    /// How to get the client ID, with the address that has to be registered.
    fn render_registration(&self, service: DriveService, cx: &mut Context<Self>) -> gpui::Div {
        let (steps, page) = registration(service);
        let redirect = service.redirect_to_register();
        div().flex().flex_col().gap_1().child(hint(cx, steps)).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .children(redirect.map(|address| {
                    div().flex().items_center().gap_2().child(address.clone()).child(ui_button(
                        cx,
                        "copy-redirect",
                        "Copy",
                        false,
                        false,
                        cx.listener(move |_, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(address.clone()))
                        }),
                    ))
                }))
                .child(ui_button(
                    cx,
                    "open-registration",
                    "Open the registration page",
                    false,
                    false,
                    cx.listener(move |_, _, _, cx| cx.open_url(page)),
                )),
        )
    }

    pub(crate) fn cancel_sign_in(&self) {
        if let Some(stop) = self.storage_form.as_ref().and_then(|form| form.sign_in.as_ref()) {
            stop.store(true, Ordering::Relaxed);
        }
    }

    /// Opens the browser and waits in the background until it comes back.
    fn sign_in_to_drive(
        &mut self,
        service: DriveService,
        values: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let started = DriveSignIn::start(
            service,
            &values[0],
            values.get(1).map(String::as_str).unwrap_or_default(),
        );
        let sign_in = match started {
            Ok(sign_in) => sign_in,
            Err(error) => {
                self.upload_status = format!("Destination not saved: {error:#}");
                cx.notify();
                return;
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(form) = &mut self.storage_form {
            form.sign_in = Some(stop.clone());
        }
        cx.open_url(sign_in.url());
        self.upload_status = "Waiting for the sign-in in your browser…".into();
        self.store_destination(
            move || {
                let account = sign_in.finish(&|| {
                    anyhow::ensure!(!stop.load(Ordering::Relaxed), "The sign-in was canceled");
                    Ok(())
                })?;
                UploadDestination::drive(account)
            },
            cx,
        );
    }

    /// Removes the login and the destination that needs it.
    pub(super) fn sign_out_of_drive(&mut self, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        let Some(app_core::StorageTarget::Drive(account)) =
            self.upload_destination.as_ref().and_then(|value| value.storage_target()).cloned()
        else {
            return;
        };
        self.upload_config_loading = true;
        self.upload_profile_checked = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    account.sign_out()?;
                    UploadDestination::forget_remembered()
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                this.upload_status = match result {
                    Ok(()) => {
                        this.upload_destination = None;
                        this.clear_upload_links();
                        this.close_upload_forms();
                        "Signed out · Uploads disabled".into()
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

    fn save_storage_form(&mut self, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        let Some(form) = &self.storage_form else {
            return;
        };
        let kind = form.kind;
        let values: Vec<String> =
            form.inputs.iter().map(|input| input.read(cx).value().to_string()).collect();
        if let StorageKind::Drive(service) = kind {
            self.sign_in_to_drive(service, values, cx);
            return;
        }
        self.upload_status = "Saving destination…".into();
        self.store_destination(move || build(kind, &values), cx);
    }

    fn store_destination(
        &mut self,
        make: impl FnOnce() -> anyhow::Result<UploadDestination> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.upload_config_loading = true;
        self.upload_profile_checked = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let destination = make()?;
                    destination.remember()?;
                    anyhow::Ok(destination)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
                if let Some(form) = &mut this.storage_form {
                    form.sign_in = None;
                }
                match result {
                    Ok(destination) => {
                        this.upload_status = format!(
                            "{} destination saved · Not tested yet",
                            destination.request_method()
                        );
                        this.upload_destination = Some(destination);
                        this.clear_upload_links();
                        this.close_upload_forms();
                    }
                    Err(error) => {
                        this.upload_status = format!("Destination not saved: {error:#}");
                    }
                }
                this.finish_quit_if_idle(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}
