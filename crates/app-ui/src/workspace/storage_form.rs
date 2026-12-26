//! Setup of destinations that are not a plain HTTP host: S3 storage, FTP servers and the cloud.
use super::*;
use app_core::{FtpProtocol, StorageTarget, UploadDestination};
use gpui::component::input::InputState;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StorageKind {
    S3,
    Ftp(FtpProtocol),
    Cloud,
}

pub(crate) struct StorageForm {
    kind: StorageKind,
    inputs: Vec<gpui::Entity<InputState>>,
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
        ..field("storage-region", "Region", "eu-central-1")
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

impl StorageKind {
    fn fields(self) -> &'static [Field] {
        match self {
            Self::S3 => &S3,
            Self::Ftp(FtpProtocol::Sftp) => &FTP,
            Self::Ftp(_) => &FTP[..6],
            Self::Cloud => &CLOUD,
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
        StorageKind::Cloud => unreachable!("handled above"),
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
        let protocols: &[FtpProtocol] =
            if app_core::storage_backend().is_some_and(|backend| (backend.sftp)()) {
                &[FtpProtocol::Ftps, FtpProtocol::Sftp, FtpProtocol::Ftp]
            } else {
                &[FtpProtocol::Ftps, FtpProtocol::Ftp]
            };
        let place = match form.kind {
            StorageKind::S3 => 0,
            StorageKind::Ftp(_) => 1,
            StorageKind::Cloud => 2,
        };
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
                        .children(["S3 storage", "FTP server", "screenshots cloud"])
                        .selected_index(Some(place))
                        .disabled(disabled)
                        .on_change(cx.listener(|this, index: &usize, window, cx| {
                            let kind = match *index {
                                0 => StorageKind::S3,
                                1 => StorageKind::Ftp(FtpProtocol::Ftps),
                                _ => StorageKind::Cloud,
                            };
                            this.open_storage_form(Some(kind), window, cx);
                        })),
                )
                .when_some(
                    match form.kind {
                        StorageKind::Ftp(protocol) => Some(protocol),
                        _ => None,
                    },
                    |view, current| {
                        view.child("Connection").child(
                            RadioGroup::new("storage-protocol")
                                .layout(gpui::Axis::Horizontal)
                                .children(protocols.iter().map(|protocol| match protocol {
                                    FtpProtocol::Ftps => "FTPS (encrypted)",
                                    FtpProtocol::Sftp => "SFTP (SSH)",
                                    FtpProtocol::Ftp => "FTP (not encrypted)",
                                }))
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
                .children(form.kind.fields().iter().zip(&form.inputs).map(
                    |(field, input)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(190.)).flex_none().child(field.label))
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(input)
                                        .id(field.id)
                                        .aria_label(field.label)
                                        .when(field.secret, |input| {
                                            input
                                                .content_type(
                                                    gpui::component::input::InputContentType::Password,
                                                )
                                                .mask_toggle()
                                        })
                                        .disabled(disabled),
                                ),
                            )
                    },
                ))
                .child(hint(cx, note))
                .child(div().flex().child(ui_button(
                    cx,
                    "save-storage",
                    "Save destination",
                    disabled,
                    true,
                    cx.listener(|this, _, _, cx| this.save_storage_form(cx)),
                ))),
        )
    }

    fn save_storage_form(&mut self, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        let Some(form) = &self.storage_form else {
            return;
        };
        let kind = form.kind;
        let values: Vec<String> = form
            .inputs
            .iter()
            .map(|input| input.read(cx).value().to_string())
            .collect();
        self.upload_config_loading = true;
        self.upload_profile_checked = true;
        self.upload_status = "Saving destination…".into();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let destination = build(kind, &values)?;
                    destination.remember()?;
                    anyhow::Ok(destination)
                })
                .await;
            this.update(cx, |this, cx| {
                this.upload_config_loading = false;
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
