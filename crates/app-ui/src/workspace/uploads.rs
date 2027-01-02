//! What was uploaded, the result of the running upload, and the destination settings.
use super::{settings::row, *};

fn copy_link(
    cx: &mut Context<CaptureWorkspace>,
    id: &'static str,
    label: &'static str,
    name: &'static str,
    url: &Option<String>,
) -> Option<Button> {
    let url = url.clone()?;
    Some(ui_button(
        cx,
        id,
        label,
        false,
        false,
        cx.listener(move |this, _, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(url.clone()));
            this.upload_status = format!("{name} link copied");
            this.clipboard_status = format!("{name} link copied to clipboard");
            cx.notify();
        }),
    ))
}

/// The link written for the place it is pasted into.
fn copy_as(
    cx: &mut Context<CaptureWorkspace>,
    id: (&'static str, usize),
    url: gpui::SharedString,
    name: gpui::SharedString,
) -> impl IntoElement + use<> {
    let owner = cx.entity().downgrade();
    Button::new(id)
        .small()
        .label(tr("Copy as"))
        .dropdown_caret(true)
        .dropdown_menu(move |menu, _, cx| {
            let Some(own) = owner
                .read_with(cx, |app, _| app.preferences.own_link_format.clone())
                .ok()
            else {
                return menu;
            };
            app_core::LinkFormat::ALL
                .into_iter()
                .filter(|format| *format != app_core::LinkFormat::Own || !own.is_empty())
                .fold(menu, |menu, format| {
                    let text = format.text(&own, &url, &name);
                    let owner = owner.clone();
                    menu.item(PopupMenuItem::new(tr(format.label())).on_click(move |_, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                        owner
                            .update(cx, |this, cx| {
                                this.clipboard_status = "Link copied".into();
                                cx.notify();
                            })
                            .ok();
                    }))
                })
        })
}

impl CaptureWorkspace {
    pub(super) fn uploads_blocked(&self) -> bool {
        self.upload_config_loading || self.upload_cancel.is_some()
    }

    pub(super) fn open_destination_form(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.uploads_blocked() || self.quitting {
            return;
        }
        self.close_upload_forms();
        self.upload_form_open = open;
        self.upload_form_method = app_core::UploadMethod::Post;
        self.upload_form_json = false;
        self.upload_form_allow_http = false;
        cx.notify();
    }

    /// Progress first, then the link and what can be done with it.
    pub(super) fn render_upload_result(
        &self,
        banner: gpui::Div,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let running = self.upload_cancel.is_some();
        let links = [
            copy_link(cx, "copy-upload-link", "Copy link", "Upload", &self.upload_url),
            self.upload_url.clone().map(|url| {
                ui_button(
                    cx,
                    "show-upload-qr",
                    "QR code",
                    !tools::installed(),
                    false,
                    cx.listener(move |this, _, _, cx| this.open_qr_dialog(Some(url.clone()), cx)),
                )
            }),
            copy_link(
                cx,
                "copy-upload-thumbnail",
                "Copy thumbnail link",
                "Thumbnail",
                &self.upload_thumbnail,
            ),
            copy_link(
                cx,
                "copy-upload-deletion",
                "Copy deletion link",
                "Deletion",
                &self.upload_deletion,
            ),
        ];
        banner
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.))
                    .flex()
                    .flex_col()
                    .child(tr(self.upload_status.clone()))
                    .children(
                        self.upload_url
                            .clone()
                            .map(|url| plain_hint(cx, url).text_xs().text_ellipsis()),
                    ),
            )
            .children(links.into_iter().flatten())
            .child(if running {
                ui_button(
                    cx,
                    "cancel-upload",
                    if self.upload_probe {
                        "Cancel test"
                    } else {
                        "Cancel upload"
                    },
                    false,
                    false,
                    cx.listener(|this, _, _, cx| this.cancel_upload(cx)),
                )
            } else {
                capture_button(
                    cx,
                    "dismiss-upload-result",
                    "Dismiss",
                    false,
                    cx.listener(|this, _, _, cx| {
                        this.clear_upload_links();
                        cx.notify();
                    }),
                )
            })
    }

    pub(super) fn render_destination(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.uploads_blocked();
        let connected = self.upload_destination.is_some();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(row(cx, "Current destination", match &self.upload_destination {
                Some(destination) => match destination.storage_target() {
                    Some(storage) => format!("{} · {}", tr(storage.label()), destination.origin()),
                    None => destination.origin(),
                },
                None => "Not set up. Enter the address of your image host, or import a ShareX uploader (.sxcu).".into(),
            }).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .when(connected, |row| {
                        row.child(ui_button(
                            cx,
                            "test-upload-destination",
                            "Send test image",
                            blocked,
                            false,
                            cx.listener(|this, _, _, cx| this.start_destination_probe(cx)),
                        ))
                        .child(ui_button(
                            cx,
                            "remember-upload-destination",
                            "Remember",
                            blocked,
                            false,
                            cx.listener(|this, _, _, cx| this.persist_upload_destination(false, cx)),
                        ))
                    })
                    .child(capture_button(
                        cx,
                        "forget-upload-destination",
                        "Forget",
                        blocked,
                        cx.listener(|this, _, _, cx| this.persist_upload_destination(true, cx)),
                    ))
                    .when(self.upload_cancel.is_some(), |row| {
                        row.child(capture_button(
                            cx,
                            "cancel-upload",
                            if self.upload_probe {
                                "Cancel test"
                            } else {
                                "Cancel upload"
                            },
                            false,
                            cx.listener(|this, _, _, cx| this.cancel_upload(cx)),
                        ))
                    }),
            ))
            .when(!self.upload_status.is_empty(), |view| {
                view.child(hint(cx, self.upload_status.clone()))
            })
            // The cloud has its own row above.
            .when(connected && !self.uses_cloud(), |view| view.child(self.render_login(cx)))
    }

    pub(super) fn render_new_destination(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.uploads_blocked();
        let connected = self.upload_destination.is_some();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(row(cx, "Add a destination", "").child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(ui_button(
                        cx,
                        "setup-upload-destination",
                        if self.upload_form_open {
                            "Cancel setup"
                        } else if connected {
                            "Set up another"
                        } else {
                            "Set up"
                        },
                        blocked,
                        !connected && !self.upload_form_open,
                        cx.listener(|this, _, _, cx| {
                            this.open_destination_form(!this.upload_form_open, cx)
                        }),
                    ))
                    .child(ui_button(
                        cx,
                        "setup-storage",
                        if self.storage_form.is_some() {
                            "Cancel setup"
                        } else {
                            "Dropbox, S3 or FTP…"
                        },
                        blocked,
                        false,
                        cx.listener(|this, _, window, cx| {
                            let kind = this
                                .storage_form
                                .is_none()
                                .then_some(storage_form::StorageKind::FIRST);
                            this.open_storage_form(kind, window, cx)
                        }),
                    ))
                    .child(ui_button(
                        cx,
                        "import-sharex-destination",
                        "Import ShareX…",
                        blocked,
                        false,
                        cx.listener(|this, _, _, cx| this.import_sharex_destination(cx)),
                    ))
                    .child(ui_button(
                        cx,
                        "load-upload-destination",
                        "Open profile…",
                        blocked,
                        false,
                        cx.listener(|this, _, _, cx| this.load_upload_destination(cx)),
                    )),
            ))
            .children(self.render_upload_form(cx))
            .children(self.render_storage_form(cx))
            // The other place for it is above and may be out of view.
            .when(
                !self.upload_status.is_empty()
                    && (self.upload_form_open || self.storage_form.is_some()),
                |view| view.child(hint(cx, self.upload_status.clone())),
            )
    }

    pub(super) fn render_saved_destinations(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.uploads_blocked();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(row(
                cx,
                "Saved destinations",
                "Give the current destination a name to switch between several.",
            )
            .when(self.upload_destination.is_some(), |view| {
                view.child(ui_button(
                    cx,
                    "save-named-upload-destination",
                    if self.upload_named_open {
                        "Cancel name"
                    } else {
                        "Save with a name…"
                    },
                    blocked,
                    false,
                    cx.listener(|this, _, _, cx| {
                        if this.uploads_blocked()
                            || this.quitting
                            || this.upload_destination.is_none()
                        {
                            return;
                        }
                        let open = !this.upload_named_open;
                        this.close_upload_forms();
                        this.upload_named_open = open;
                        cx.notify();
                    }),
                ))
            }))
            .when(!self.upload_named.is_empty(), |view| {
                view.child(self.render_named_destinations(cx))
            })
            .children(self.render_named_form(cx))
    }

    /// Only Windows has a credential store connected so far.
    fn render_login(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.uploads_blocked();
        let target = self
            .upload_destination
            .as_ref()
            .and_then(|value| value.credential_target());
        let storage = self.upload_destination.as_ref().and_then(|value| value.storage_target());
        if let Some(app_core::StorageTarget::Drive(_)) = storage {
            return row(
                cx,
                "Login",
                "Signing out removes the login from this computer. You can also withdraw the access on the website of the service.",
            )
            .child(ui_button(
                cx,
                "sign-out-drive",
                "Sign out",
                blocked,
                false,
                cx.listener(|this, _, _, cx| this.sign_out_of_drive(cx)),
            ));
        }
        if storage.is_some() {
            return row(
                cx,
                "Login",
                "This destination already has its login. Set it up again to change it.",
            );
        }
        if !cfg!(target_os = "windows") {
            return row(cx, "Login", "Logins are only available on Windows.");
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                row(cx, "Login", "For a host that asks for a token, an API key or a password.")
                    .child(ui_button(
                        cx,
                        "save-upload-credential",
                        if self.upload_credential_open {
                            "Cancel login"
                        } else {
                            "Add login…"
                        },
                        blocked,
                        false,
                        cx.listener(|this, _, _, cx| {
                            if this.uploads_blocked()
                                || this.quitting
                                || this.upload_destination.is_none()
                            {
                                return;
                            }
                            let open = !this.upload_credential_open;
                            let auth = this
                                .upload_destination
                                .as_ref()
                                .and_then(|destination| destination.authentication())
                                .unwrap_or(app_core::UploadAuthentication::Bearer);
                            this.close_upload_forms();
                            this.upload_credential_open = open;
                            this.upload_credential_auth = auth;
                            cx.notify();
                        }),
                    ))
                    .when(target.is_some(), |row| {
                        row.child(capture_button(
                            cx,
                            "remove-upload-credential",
                            "Remove login",
                            blocked,
                            cx.listener(|this, _, _, cx| this.remove_upload_credential(cx)),
                        ))
                    }),
            )
            .children(self.render_credential_form(cx))
            .children(target.map(|target| {
                let copied = target.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(hint(cx, format!("Windows Credential Manager entry: {target}")))
                    .child(capture_button(
                        cx,
                        "copy-upload-credential-target",
                        "Copy entry name",
                        false,
                        cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copied.clone()));
                            this.clipboard_status = "Credential target copied (no token)".into();
                            cx.notify();
                        }),
                    ))
            }))
    }

    pub(super) fn render_destination_files(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.uploads_blocked();
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .child(ui_button(
                cx,
                "export-upload-configuration",
                "Export destinations…",
                blocked,
                false,
                cx.listener(|this, _, _, cx| this.export_upload_configuration(cx)),
            ))
            .child(ui_button(
                cx,
                "import-upload-configuration",
                "Import destinations…",
                blocked,
                false,
                cx.listener(|this, _, _, cx| this.import_upload_configuration(cx)),
            ))
            .when(
                self.upload_destination
                    .as_ref()
                    .is_some_and(|value| value.storage_target().is_none()),
                |row| {
                row.child(ui_button(
                    cx,
                    "export-sharex-destination",
                    "Export as ShareX…",
                    blocked,
                    false,
                    cx.listener(|this, _, _, cx| this.export_sharex_destination(cx)),
                ))
            });
        row(cx, "Import and export", "Exported files never contain passwords or tokens.").child(buttons)
    }

    fn render_upload_form(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let inputs = self.upload_form_inputs.as_ref()?;
        let disabled = self.uploads_blocked();
        let post = self.upload_form_method == app_core::UploadMethod::Post;
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .text_sm()
                .child(tr("Upload address"))
                .child(
                    Input::new(&inputs[0])
                        .id("upload-setup-url")
                        .aria_label(tr("Upload endpoint URL"))
                        .disabled(disabled),
                )
                .child(tr("Send as"))
                .child(
                    RadioGroup::new("upload-setup-method")
                        .layout(gpui::Axis::Horizontal)
                        .children(["Form file (POST)", "Raw image (PUT)"].map(tr))
                        .selected_index(Some(usize::from(!post)))
                        .disabled(disabled)
                        .on_change(cx.listener(|this, index, _, cx| {
                            this.upload_form_method = if *index == 0 {
                                app_core::UploadMethod::Post
                            } else {
                                app_core::UploadMethod::Put
                            };
                            cx.notify();
                        })),
                )
                .when(post, |view| {
                    view.child(tr("Form field name")).child(
                        Input::new(&inputs[1])
                            .id("upload-setup-field")
                            .aria_label(tr("Multipart file field"))
                            .disabled(disabled),
                    )
                })
                .child(tr("The server answers with"))
                .child(
                    RadioGroup::new("upload-setup-response")
                        .layout(gpui::Axis::Horizontal)
                        .children(["The link as text", "JSON containing the link"].map(tr))
                        .selected_index(Some(usize::from(self.upload_form_json)))
                        .disabled(disabled)
                        .on_change(cx.listener(|this, index, _, cx| {
                            this.upload_form_json = *index == 1;
                            cx.notify();
                        })),
                )
                .when(self.upload_form_json, |view| {
                    view.child(
                        Input::new(&inputs[2])
                            .id("upload-setup-pointer")
                            .aria_label(tr("JSON pointer to link, for example /url"))
                            .disabled(disabled),
                    )
                })
                .child(
                    crate::ui::Checkbox::new("upload-setup-http")
                        .label(tr("Allow unencrypted HTTP for this destination"))
                        .checked(self.upload_form_allow_http)
                        .disabled(disabled)
                        .on_change(cx.listener(|this, checked, _, cx| {
                            this.upload_form_allow_http = *checked;
                            cx.notify();
                        })),
                )
                .child(
                    div().flex().child(ui_button(
                        cx,
                        "use-upload-setup",
                        "Use for this session",
                        disabled,
                        true,
                        cx.listener(|this, _, _, cx| this.use_upload_form(cx)),
                    )),
                ),
        )
    }

    fn render_named_destinations(&self, cx: &mut Context<Self>) -> gpui::Div {
        let disabled = self.uploads_blocked();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(self.upload_named.iter().enumerate().map(|(index, entry)| {
                let name = entry.name().to_string();
                let remove = name.clone();
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(140.))
                            .text_ellipsis()
                            .child(tr(format!("{} · {}", entry.name(), entry.profile().origin()))),
                    )
                    .child(
                        Button::new(("use-named-upload", index))
                            .outline()
                            .small()
                            .label(tr("Use"))
                            .disabled(disabled)
                            .accessibility_label(tr(format!("Use named destination {name}")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.choose_destination(&name, cx)
                            })),
                    )
                    .child(
                        Button::new(("remove-named-upload", index))
                            .ghost()
                            .small()
                            .label(tr("Remove"))
                            .disabled(disabled)
                            .accessibility_label(tr(format!("Remove named destination {remove}")))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_named_upload_destination(&remove, cx)
                            })),
                    )
            }))
    }

    fn render_named_form(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let input = self.upload_named_input.as_ref()?;
        let disabled = self.uploads_blocked();
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    div().w(px(240.)).child(
                        Input::new(input)
                            .id("upload-named-name")
                            .aria_label(tr("Named destination name"))
                            .disabled(disabled),
                    ),
                )
                .child(ui_button(
                    cx,
                    "use-named-upload-save",
                    "Save destination",
                    disabled,
                    true,
                    cx.listener(|this, _, _, cx| this.save_named_upload_destination(cx)),
                ))
                .child(hint(cx, "An existing name is replaced.")),
        )
    }

    fn render_credential_form(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let inputs = self.upload_credential_inputs.as_ref()?;
        let disabled = self.uploads_blocked();
        let basic = self.upload_credential_auth == app_core::UploadAuthentication::Basic;
        Some(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .text_sm()
                .child(hint(
                    cx,
                    "Stored in Windows Credential Manager, never in the destination file. Requires HTTPS.",
                ))
                .child(tr("Entry name"))
                .child(
                    Input::new(&inputs[0])
                        .id("upload-credential-reference")
                        .aria_label(tr("Credential reference name"))
                        .disabled(disabled),
                )
                .child(
                    RadioGroup::new("upload-credential-auth")
                        .layout(gpui::Axis::Horizontal)
                        .children(["Bearer token", "API key", "User name and password"].map(tr))
                        .selected_index(Some(match self.upload_credential_auth {
                            app_core::UploadAuthentication::Bearer => 0,
                            app_core::UploadAuthentication::ApiKey => 1,
                            app_core::UploadAuthentication::Basic => 2,
                        }))
                        .disabled(disabled)
                        .on_change(cx.listener(|this, index, _, cx| {
                            this.upload_credential_auth = match *index {
                                1 => app_core::UploadAuthentication::ApiKey,
                                2 => app_core::UploadAuthentication::Basic,
                                _ => app_core::UploadAuthentication::Bearer,
                            };
                            cx.notify();
                        })),
                )
                .when(basic, |view| {
                    view.child(tr("User name")).child(
                        Input::new(&inputs[1])
                            .id("upload-credential-username")
                            .aria_label(tr("Basic username"))
                            .disabled(disabled),
                    )
                })
                .child(tr(if basic { "Password" } else { "Token" }))
                .child(
                    Input::new(&inputs[2])
                        .id("upload-credential-secret")
                        .aria_label(tr("Upload credential secret"))
                        .password()
                        .mask_toggle()
                        .disabled(disabled),
                )
                .child(
                    div().flex().child(ui_button(
                        cx,
                        "use-upload-credential",
                        "Save login",
                        disabled,
                        true,
                        cx.listener(|this, _, _, cx| this.save_upload_credential(cx)),
                    )),
                ),
        )
    }

    /// Beside the shortcut of a command, once there is something to choose from.
    pub(super) fn render_task_destination(
        &self,
        task: usize,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let disabled = self.settings_loading
            || self.settings_saving
            || self.output_directory.is_none()
            || self.uploads_blocked();
        let names: Vec<&str> = self.upload_named.iter().map(|entry| entry.name()).collect();
        if names.is_empty() {
            return None;
        }
        let wanted = &self.upload_task_defaults[task];
        let selected = names
            .iter()
            .position(|name| !wanted.is_empty() && name == wanted)
            .map_or(0, |index| index + 1);
        Some(div().child(choice_menu(
            cx,
            ("upload-task-default", task),
            format!("Destination for {}", app_core::CaptureHotkeys::LABELS[task]),
            std::iter::once("Current destination")
                .chain(names)
                .map(|name| name.to_owned().into())
                .collect(),
            selected,
            disabled,
            move |this, index, cx| this.choose_upload_task_default(task, index, cx),
        )))
    }

    pub(super) fn render_uploads(&self, cx: &mut Context<Self>) -> gpui::Div {
        let revision = self.upload_history_revision;
        let colors = cx.theme().colors;
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_2()
            .child(self.back_to_images(cx))
            .child(hint(cx, self.upload_history_status.clone()))
            .child(
                div()
                    .id("upload-history-list")
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.upload_history_entries.iter().map(|entry| {
                        let id = entry.id;
                        let url = entry.url.clone();
                        let page = url.clone();
                        let code = url.clone();
                        div()
                            .id(gpui::SharedString::from(format!("upload-history-{id}")))
                            .px_3()
                            .py_2()
                            .rounded(px(theme::current(cx).radius))
                            .bg(colors.group_box)
                            .border_1()
                            .border_color(colors.border)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(64.))
                                    .h(px(44.))
                                    .rounded(px(theme::current(cx).radius))
                                    .overflow_hidden()
                                    .bg(colors.background)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .map(|view| match self.upload_history_pictures.get(&id) {
                                        Some(picture) => view.child(
                                            img(picture.clone())
                                                .size_full()
                                                .object_fit(gpui::ObjectFit::Contain),
                                        ),
                                        None => view.child(ui_icon(cx, "upload-picture", 16.)),
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(200.))
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div().text_sm().text_ellipsis().child(entry.filename.to_string()),
                                    )
                                    .child(hint(cx, entry.url.to_string()).text_ellipsis())
                                    .child(hint(cx, age(&entry.created_at))),
                            )
                            .child(ui_button(
                                cx,
                                "copy-upload-history-link",
                                "Copy link",
                                false,
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    if this.upload_history_visible
                                        && this.upload_history_revision == revision
                                        && this
                                            .upload_history_entries
                                            .iter()
                                            .any(|entry| entry.id == id)
                                    {
                                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                            url.to_string(),
                                        ));
                                        this.clipboard_status = "Upload history link copied".into();
                                        cx.notify();
                                    }
                                }),
                            ))
                            .child(copy_as(
                                cx,
                                ("copy-upload-as", id as usize),
                                gpui::SharedString::new(&*entry.url),
                                gpui::SharedString::new(&*entry.filename),
                            ))
                            .child(ui_button(
                                cx,
                                "upload-history-qr",
                                "QR code",
                                !tools::installed(),
                                false,
                                cx.listener(move |this, _, _, cx| {
                                    this.open_qr_dialog(Some(code.to_string()), cx)
                                }),
                            ))
                            .child(ui_button(
                                cx,
                                "open-upload-history-link",
                                "Open in browser",
                                false,
                                false,
                                move |_, _, cx| cx.open_url(&page),
                            ))
                            .child(capture_button(
                                cx,
                                "remove-upload-history-link",
                                "Remove",
                                self.upload_history_loading || self.history_mutating,
                                cx.listener(move |this, _, _, cx| {
                                    this.remove_upload_entry(id, revision, cx)
                                }),
                            ))
                            .when(entry.remote.is_some(), |view| {
                                view.child(capture_button(
                                    cx,
                                    "delete-upload",
                                    "Delete from the server…",
                                    self.upload_deleting.is_some(),
                                    cx.listener(move |this, _, _, cx| {
                                        this.ask_to_delete_upload(id, cx)
                                    }),
                                ))
                            })
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(capture_button(
                        cx,
                        "upload-history-latest",
                        "Newest",
                        self.upload_history_loading,
                        cx.listener(|this, _, _, cx| this.refresh_upload_history(None, cx)),
                    ))
                    .child(capture_button(
                        cx,
                        "upload-history-older",
                        "Older",
                        self.upload_history_loading || !self.upload_history_more,
                        cx.listener(|this, _, _, cx| {
                            if let Some(entry) = this.upload_history_entries.last() {
                                this.refresh_upload_history(Some(entry.id), cx);
                            }
                        }),
                    )),
            )
    }
}
