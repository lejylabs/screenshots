//! All images in one place: a picture grid and, for the chosen image, what to do with it.
use super::*;
use crate::upload_source::{CardUpload, UploadTarget};
use gpui::component::{
    empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
    menu::{ContextMenuExt as _, PopupMenu},
};

const CARD_WIDTH: f32 = 176.;
const THUMB_HEIGHT: f32 = 112.;
/// Fixed, because a scrolling grid would otherwise squeeze its rows.
const CARD_HEIGHT: f32 = THUMB_HEIGHT + 68.;
const DETAIL_WIDTH: f32 = 248.;
/// Below this content width the detail panel moves above the grid.
const SIDE_BY_SIDE: f32 = 620.;

pub(super) fn side_by_side(width: f32) -> bool {
    width >= SIDE_BY_SIDE
}

pub(super) fn columns(width: f32) -> usize {
    let grid = if side_by_side(width) {
        width - DETAIL_WIDTH - 16.
    } else {
        width
    };
    ((grid + 12.) / (CARD_WIDTH + 12.)).floor().clamp(1., 6.) as usize
}

enum Subject<'a> {
    /// Captured in this session, saved or not.
    Latest,
    Saved(&'a app_core::HistoryEntry),
}

/// Actions for one saved image; revision checks keep an old menu from touching a new page.
fn image_menu(
    menu: PopupMenu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    id: i64,
    revision: u64,
    cx: &App,
) -> PopupMenu {
    let Some(app) = owner.upgrade() else {
        return menu;
    };
    let app = app.read(cx);
    let blocked = app.capturing || app.copying || app.saving || app.quitting;
    let busy = app.busy();
    let upload_blocked = blocked || app.upload_destination.is_none() || app.uploads_blocked();
    let tools_blocked = app.tool_busy || !crate::tools::installed();
    let recording = app
        .history_entries
        .iter()
        .any(|entry| entry.id == id && entry.is_recording());
    let recording_groups: [&[(&'static str, HistoryCommand, bool)]; 4] = [
        &[
            ("Open in default app", HistoryCommand::Open, false),
            #[cfg(target_os = "windows")]
            ("Trim or convert…", HistoryCommand::Trim, blocked || app.cutting.is_some()),
            ("Upload file", HistoryCommand::Upload, upload_blocked),
        ],
        &[("Copy SHA-256", HistoryCommand::Hash, tools_blocked)],
        &[
            ("Show in folder", HistoryCommand::Reveal, false),
            #[cfg(target_os = "windows")]
            ("Copy file", HistoryCommand::CopyFile, blocked),
            ("Copy file path", HistoryCommand::CopyPath, blocked),
        ],
        &[("Remove from library", HistoryCommand::Remove, blocked)],
    ];
    let image_groups: [&[(&'static str, HistoryCommand, bool)]; 4] = [
        &[
            ("Edit a copy", HistoryCommand::Edit, busy),
            ("Copy image", HistoryCommand::CopyImage, busy),
            ("Background and effects…", HistoryCommand::Style, busy),
            ("Upload image", HistoryCommand::Upload, upload_blocked),
            ("Pin to the screen", HistoryCommand::Pin, app.quitting),
        ],
        &[
            ("Copy text from image", HistoryCommand::ReadText, tools_blocked),
            ("Read QR code", HistoryCommand::ReadQr, tools_blocked),
            ("Copy SHA-256", HistoryCommand::Hash, tools_blocked),
        ],
        &[
            ("Open in default app", HistoryCommand::Open, false),
            ("Show in folder", HistoryCommand::Reveal, false),
            #[cfg(target_os = "windows")]
            ("Copy file", HistoryCommand::CopyFile, blocked),
            ("Copy file path", HistoryCommand::CopyPath, blocked),
            ("Export a copy…", HistoryCommand::Export, busy),
        ],
        &[
            ("Relink image…", HistoryCommand::Relink, blocked),
            ("Remove from library", HistoryCommand::Remove, blocked),
        ],
    ];
    let groups = if recording { recording_groups } else { image_groups };
    let mut menu = menu.min_w(px(210.));
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            menu = menu.separator();
        }
        for (label, command, disabled) in group.iter().copied() {
            let owner = owner.clone();
            menu = menu.item(PopupMenuItem::new(tr(label)).disabled(disabled).on_click(
                move |_, _, cx| {
                    owner
                        .update(cx, |this, cx| {
                            this.run_history_command(id, revision, command, cx)
                        })
                        .ok();
                },
            ));
        }
    }
    menu
}

impl CaptureWorkspace {
    /// Follows the entry in the detail panel, so a draft never lands on another image.
    pub(super) fn init_tags_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui::component::input::{InputEvent, InputState};
        let focused = (self.page == ControlPage::History)
            .then(|| self.focused_entry())
            .flatten()
            .map(|entry| (entry.id, entry.details.tags.clone()));
        let Some((id, tags)) = focused else {
            self.tags_input = None;
            return;
        };
        if self.tags_input.as_ref().is_some_and(|(current, ..)| *current == id) {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(tags)
                .placeholder(tr("Tags, separated by commas"))
                .validate(|value, _| value.len() <= 1024 && !value.chars().any(char::is_control))
        });
        let enter = cx.subscribe(&input, |this, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.save_tags(cx);
            }
        });
        self.tags_input = Some((id, input, enter));
    }

    fn save_tags(&mut self, cx: &mut Context<Self>) {
        let (Some((id, input, _)), Some(database)) = (&self.tags_input, &self.history_database)
        else {
            return;
        };
        let (id, database) = (*id, database.clone());
        let tags = input.read(cx).value().to_string();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn(async move { app_core::set_capture_tags(&database, id, &tags) })
                .await;
            this.update(cx, |this, cx| {
                match saved {
                    Ok(tags) => {
                        if let Some(entry) =
                            this.history_entries.iter_mut().find(|entry| entry.id == id)
                        {
                            entry.details.tags = tags;
                        }
                        this.history_status = "Tags saved".into();
                    }
                    Err(error) => this.history_status = format!("Tags not saved: {error:#}"),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn render_tags(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let (_, input, _) = self.tags_input.as_ref()?;
        Some(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(input).id("image-tags").small().aria_label(tr("Tags"))),
                )
                .child(quiet_button(
                    cx,
                    "save-image-tags",
                    "Save",
                    false,
                    false,
                    cx.listener(|this, _, _, cx| this.save_tags(cx)),
                )),
        )
    }

    fn has_latest(&self) -> bool {
        self.last_capture.is_some() || self.last_saved.is_some()
    }

    fn subject(&self) -> Option<Subject<'_>> {
        if let Some(entry) = self
            .history_focus
            .and_then(|id| self.history_entries.iter().find(|entry| entry.id == id))
        {
            return Some(Subject::Saved(entry));
        }
        if self.has_latest() {
            return Some(Subject::Latest);
        }
        self.history_entries.first().map(Subject::Saved)
    }

    /// Entry whose card is highlighted; the unsaved latest capture has none.
    fn focused_entry(&self) -> Option<&app_core::HistoryEntry> {
        match self.subject()? {
            Subject::Saved(entry) => Some(entry),
            Subject::Latest => {
                let path = self.last_saved.as_ref()?;
                self.history_entries.iter().find(|entry| &entry.path == path)
            }
        }
    }

    /// The latest capture keeps its in-memory actions when its saved card is chosen.
    fn focus_entry(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(entry) = self.history_entries.iter().find(|entry| entry.id == id) else {
            return;
        };
        self.history_focus = (self.last_saved.as_ref() != Some(&entry.path)).then_some(id);
        cx.notify();
    }

    fn move_focus(&mut self, by: isize, window: &Window, cx: &mut Context<Self>) {
        if !self.grid_focus.is_focused(window) || self.history_entries.is_empty() {
            cx.propagate();
            return;
        }
        let current = self
            .focused_entry()
            .map(|entry| entry.id)
            .and_then(|id| self.history_entries.iter().position(|entry| entry.id == id));
        let next = match current {
            Some(index) => index.saturating_add_signed(by).min(self.history_entries.len() - 1),
            None => 0,
        };
        self.focus_entry(self.history_entries[next].id, cx);
        self.grid_scroll
            .scroll_to_item(next + usize::from(self.unsaved_latest()));
    }

    /// A capture that is not in the library still gets the first place.
    fn unsaved_latest(&self) -> bool {
        self.last_capture.is_some() && self.last_saved.is_none()
    }

    fn focused_command(
        &mut self,
        command: HistoryCommand,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.grid_focus.is_focused(window) {
            cx.propagate();
            return;
        }
        match (self.focused_entry().map(|entry| entry.id), command) {
            (Some(id), _) if !self.busy() => {
                self.run_history_command(id, self.history_revision, command, cx)
            }
            (None, HistoryCommand::Edit) if !self.busy() => self.open_redaction_editor(cx),
            (None, HistoryCommand::CopyImage) if !self.busy() => self.copy_last_capture(cx),
            _ => {}
        }
    }

    pub(super) fn render_library(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let side = side_by_side(page.width);
        let nothing = self.history_entries.is_empty() && !self.has_latest();
        let detail = self.render_detail(page, side, cx);
        let grid = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .when(!self.history_selected.is_empty(), |view| {
                view.child(self.render_library_selection(page, cx))
            })
            .when(nothing && !self.history_loading, |view| {
                view.child(self.render_empty(page, cx))
            })
            .when(!nothing, |view| {
                let cards = self.render_grid(page, cx);
                view.child(if side {
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(
                            cards
                                .size_full()
                                // Room for the scrollbar beside the cards.
                                .pr(px(12.))
                                .overflow_y_scroll()
                                .track_scroll(&self.grid_scroll),
                        )
                        .vertical_scrollbar(&self.grid_scroll)
                        .into_any_element()
                } else {
                    cards.into_any_element()
                })
                .child(self.render_paging(cx).when(side, |bar| bar.pb_2()))
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when(side, |view| view.flex_1().min_h_0())
            .child(self.render_library_bar(page, cx))
            .map(|view| {
                if side {
                    view.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .gap_4()
                            .child(grid.h_full())
                            .children(detail.map(|detail| {
                                div()
                                    .id("image-detail")
                                    .flex_none()
                                    .h_full()
                                    .pb_3()
                                    .overflow_y_scroll()
                                    .child(detail)
                            })),
                    )
                } else {
                    view.children(detail).child(grid)
                }
            })
    }

    fn render_library_bar(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        const FILTERS: &[(&str, app_core::HistoryFilter)] = &[
            ("Everything", app_core::HistoryFilter::All),
            ("Captures", app_core::HistoryFilter::Captures),
            ("Added images", app_core::HistoryFilter::Imports),
            #[cfg(target_os = "windows")]
            ("Recordings", app_core::HistoryFilter::Recordings),
        ];
        let blocked = page.unavailable || self.preview_active;
        let owner = cx.entity().downgrade();
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w(px(120.))
                    .children(self.history_search_input.as_ref().map(|input| {
                        Input::new(input)
                            .id("library-search")
                            .aria_label(tr("Search library"))
                            .prefix(ui_icon(cx, "search-commands", 14.))
                            .disabled(self.history_mutating)
                    })),
            )
            .child(choice_menu(
                cx,
                ("history-filter", 0),
                "Show".into(),
                FILTERS.iter().map(|(label, _)| (*label).into()).collect(),
                FILTERS
                    .iter()
                    .position(|(_, filter)| *filter == self.history_filter)
                    .unwrap_or(0),
                self.history_mutating,
                |this, index, cx| {
                    if let Some((_, filter)) = FILTERS.get(index) {
                        this.set_history_filter(*filter, cx);
                    }
                },
            ))
            .child(
                Button::new("add-image")
                    .outline()
                    .small()
                    .label(tr("Add"))
                    .dropdown_caret(true)
                    .disabled(blocked)
                    .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _, cx| {
                        commands(
                            menu,
                            &owner,
                            &[Cmd::OpenImage, Cmd::PasteImage, Cmd::AddImages],
                            cx,
                        )
                    }),
            )
    }

    fn render_empty(&self, page: Page, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = !self.history_query.trim().is_empty()
            || self.history_filter != app_core::HistoryFilter::All;
        let empty = Empty::new().py_12().header(
            EmptyHeader::new()
                .media(
                    EmptyMedia::new()
                        .with_variant(EmptyMediaVariant::Icon)
                        .child(ui_icon(
                            cx,
                            if searching { "search-commands" } else { "capture-options" },
                            22.,
                        )),
                )
                .title(EmptyTitle::new().child(tr(if searching {
                    "No matching images"
                } else {
                    "No screenshots yet"
                })))
                .description(EmptyDescription::new().child(tr(if searching {
                    "Try another word or show all images."
                } else {
                    "Pick an area or a window, then copy, save or annotate it. You can also drop an image here."
                }))),
        );
        if searching {
            return empty;
        }
        empty.content(
            EmptyContent::new().child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(ui_button(
                        cx,
                        "workspace-annotate",
                        "New screenshot",
                        page.unavailable,
                        true,
                        cx.listener(|this, _, _, cx| this.select_region_to_edit(cx)),
                    ))
                    .child(key_hint("n", cx)),
            ),
        )
    }

    fn render_grid(&self, page: Page, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let columns = self.grid_columns;
        let focused = self.focused_entry().map(|entry| entry.id);
        let unsaved = self
            .unsaved_latest()
            .then(|| self.render_unsaved_card(cx));
        div()
            .id("capture-history-list")
            .key_context("LibraryGrid")
            .track_focus(&self.grid_focus)
            .on_action(cx.listener(|this, _: &EditImage, window, cx| {
                this.focused_command(HistoryCommand::Edit, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CopyImage, window, cx| {
                this.focused_command(HistoryCommand::CopyImage, window, cx)
            }))
            .on_action(cx.listener(|this, _: &RemoveImage, window, cx| {
                this.focused_command(HistoryCommand::Remove, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &PreviousImage, window, cx| this.move_focus(-1, window, cx)),
            )
            .on_action(cx.listener(|this, _: &NextImage, window, cx| this.move_focus(1, window, cx)))
            .on_action(cx.listener(|this, _: &ImageAbove, window, cx| {
                this.move_focus(-(this.grid_columns as isize), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ImageBelow, window, cx| {
                this.move_focus(this.grid_columns as isize, window, cx)
            }))
            .grid()
            .grid_cols(columns as u16)
            .gap_3()
            .content_start()
            .children(unsaved)
            .children(self.history_entries.iter().map(|entry| {
                self.render_library_card(entry, focused == Some(entry.id), page, cx)
            }))
    }

    fn card_frame(&self, focused: bool, cx: &App) -> gpui::Div {
        let theme = theme::current(cx);
        let colors = cx.theme().colors;
        div()
            .min_w_0()
            .h(px(CARD_HEIGHT))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(theme.panel_radius))
            .bg(colors.group_box)
            .border_1()
            .border_color(if focused {
                gpui::Hsla::from(rgb(theme.capture))
            } else {
                colors.border
            })
            .cursor_pointer()
            .hover(|card| card.bg(colors.button_hover))
    }

    fn render_unsaved_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors;
        let focused = matches!(self.subject(), Some(Subject::Latest));
        self.card_frame(focused, cx)
            .id("unsaved-capture")
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                window.focus(&this.grid_focus, cx);
                this.history_focus = None;
                if event.click_count() >= 2 && !this.busy() {
                    this.open_redaction_editor(cx);
                }
                cx.notify();
            }))
            .child(
                div()
                    .flex_none()
                    .h(px(THUMB_HEIGHT))
                    .bg(colors.background)
                    .relative()
                    .children(self.last_render.clone().map(|render| {
                        img(render).size_full().object_fit(gpui::ObjectFit::Contain)
                    }))
                    .children(self.last_capture.as_ref().and_then(|shot| {
                        let target = UploadTarget::Pixels(Arc::downgrade(&shot.pixels));
                        self.render_card_upload(&target, cx)
                    })),
            )
            .child(
                div()
                    .px_2()
                    .py_1()
                    .flex()
                    .flex_col()
                    .child(div().text_sm().child(tr("Latest screenshot")))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(tr("Not saved")),
                    ),
            )
    }

    fn render_library_card(
        &self,
        entry: &app_core::HistoryEntry,
        focused: bool,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = theme::current(cx);
        let colors = cx.theme().colors;
        let revision = self.history_revision;
        let id = entry.id;
        let selected = self.history_selected.contains(&id);
        let selecting = !self.history_selected.is_empty();
        let thumb = self.history_thumbs.get(&id).cloned();
        let failed = self.history_thumb_failed.contains(&id);
        let recording = entry.is_recording();
        let upload = self.render_card_upload(&UploadTarget::File(entry.path.clone()), cx);
        let badge = match self.history_lengths.get(&id) {
            Some(length) => format!("{} · {}", entry.format_name(), clock(*length)),
            None => entry.format_name().to_owned(),
        };
        let name = file_name(&entry.path);
        let group = gpui::SharedString::from(format!("image-card-{id}"));
        let (menu_owner, context_owner) = (cx.entity().downgrade(), cx.entity().downgrade());
        self.card_frame(focused || selected, cx)
            .id(gpui::SharedString::from(format!("history-entry-{id}")))
            .test_support()
            .group(group.clone())
            .aria_label(name.clone())
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                window.focus(&this.grid_focus, cx);
                if event.modifiers().secondary(cx) {
                    this.toggle_history_selection(id, revision, cx);
                    return;
                }
                this.focus_entry(id, cx);
                let open = recording && event.click_count() >= 2;
                if this.history_thumb_failed.contains(&id) && !open {
                    this.preview_history_image(id, revision, cx);
                } else if event.click_count() >= 2 && !this.busy() {
                    this.run_history_command(id, revision, HistoryCommand::Edit, cx);
                }
            }))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .h(px(THUMB_HEIGHT))
                    .bg(colors.background)
                    .child(
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .text_color(colors.muted_foreground)
                            .when(failed, |view| view.child(tr("No preview · click to retry")))
                            .children(thumb.map(|render| {
                                img(render).size_full().object_fit(gpui::ObjectFit::Contain)
                            })),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_1()
                            .left_1()
                            .p(px(3.))
                            .rounded(px(theme.radius))
                            .bg(colors.group_box)
                            .when(!selected && !selecting, |view| {
                                view.opacity(0.).group_hover(group, |view| view.opacity(1.))
                            })
                            .child(
                                gpui::component::checkbox::Checkbox::new("select-history-entry")
                                    .accessibility_label(tr(format!("Select {name}")))
                                    .checked(selected)
                                    .small()
                                    .disabled(self.history_loading || self.history_mutating)
                                    .on_change(cx.listener(move |this, checked, _, cx| {
                                        cx.stop_propagation();
                                        if this.history_selected.contains(&id) != *checked {
                                            this.toggle_history_selection(id, revision, cx);
                                        }
                                    })),
                            ),
                    )
                    .map(|view| match upload {
                        Some(upload) => view.child(upload),
                        None => view.child(
                            div()
                                .absolute()
                                .bottom_1()
                                .right_1()
                                .px_1()
                                .rounded(px(theme.radius))
                                .bg(colors.group_box.opacity(0.88))
                                .text_xs()
                                .child(badge),
                        ),
                    }),
            )
            .child(
                div()
                    .pl_2()
                    .py_1()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_ellipsis().child(name))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .text_ellipsis()
                                    .child(size_facts(entry)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .text_ellipsis()
                                    .child(tr(age(&entry.created_at))),
                            ),
                    )
                    .child(
                        Button::new("history-more-actions")
                            .ghost()
                            .small()
                            .accessibility_label(tr("More actions"))
                            .icon(ui_icon(cx, "history-more-actions", 16.))
                            .disabled(self.history_loading || self.history_mutating)
                            .dropdown_menu(move |menu, _, cx| {
                                image_menu(menu, &menu_owner, id, revision, cx)
                            }),
                    ),
            )
            .when(page.busy, |card| card.cursor_default())
            .context_menu(move |menu, _, cx| {
                image_menu(menu, &context_owner, id, revision, cx)
            })
    }

    /// A strip along the lower edge of the picture; nothing when there is no upload to report.
    fn render_card_upload(&self, target: &UploadTarget, cx: &App) -> Option<impl IntoElement + use<>> {
        let colors = cx.theme().colors;
        let (text, percent, error) = match self.card_uploads.of(target)? {
            CardUpload::Failed(error) => ("Upload failed".to_owned(), None, Some(error.to_owned())),
            CardUpload::Running(progress) => upload_progress(progress),
        };
        let failed = error.is_some();
        Some(
            div()
                .id("card-upload")
                .test_support()
                .aria_label(tr(text.clone()))
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .px_2()
                .py_1()
                .flex()
                .flex_col()
                .gap_1()
                .bg(colors.group_box.opacity(0.92))
                .text_xs()
                .when(failed, |view| view.text_color(colors.danger))
                .child(tr(text))
                .children(percent.map(|percent| {
                    gpui::component::progress::Progress::new("card-upload-progress").value(percent)
                }))
                .when_some(error, |view, error| {
                    view.tooltip(move |window, cx| {
                        gpui::component::tooltip::Tooltip::new(tr(error.clone())).build(window, cx)
                    })
                }),
        )
    }

    fn render_paging(&self, cx: &mut Context<Self>) -> gpui::Div {
        let revision = self.history_revision;
        let paging = self.history_loading || self.history_mutating;
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(tr(self.history_status.clone())),
            )
            .child(quiet_button(
                cx,
                "select-history-page",
                "Select all",
                paging || self.history_entries.is_empty(),
                false,
                cx.listener(move |this, _, _, cx| this.select_history_page(revision, cx)),
            ))
            .child(quiet_button(
                cx,
                "history-latest",
                "Newest",
                paging,
                false,
                cx.listener(|this, _, _, cx| this.refresh_history(None, cx)),
            ))
            .child(quiet_button(
                cx,
                "history-older",
                "Older",
                paging || !self.history_has_more,
                false,
                cx.listener(|this, _, _, cx| {
                    if let Some(entry) = this.history_entries.last() {
                        this.refresh_history(Some(entry.id), cx);
                    }
                }),
            ))
    }

    fn render_library_selection(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let colors = cx.theme().colors;
        let revision = self.history_revision;
        let blocked = page.busy || self.history_loading;
        div()
            .px_2()
            .py_1()
            .rounded(px(theme::current(cx).radius))
            .bg(colors.button)
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .px_1()
                    .text_sm()
                    .child(tr(format!("{} selected", self.history_selected.len()))),
            )
            .child(quiet_button(
                cx,
                "export-history-selection",
                "Export…",
                blocked,
                false,
                cx.listener(move |this, _, _, cx| this.export_selected_history(revision, cx)),
            ))
            .child(quiet_button(
                cx,
                "remove-history-selection",
                "Remove from library",
                blocked,
                false,
                cx.listener(move |this, _, _, cx| {
                    if this.history_revision == revision {
                        this.remove_history_captures(this.history_selected.clone(), cx);
                    }
                }),
            ))
            .child(quiet_button(
                cx,
                "clear-history-selection",
                "Clear",
                self.history_mutating,
                false,
                cx.listener(move |this, _, _, cx| {
                    if this.history_visible
                        && !this.history_mutating
                        && !this.history_loading
                        && this.history_revision == revision
                    {
                        this.history_selected.clear();
                        cx.notify();
                    }
                }),
            ))
    }

    fn render_detail(&self, page: Page, side: bool, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let colors = cx.theme().colors;
        let subject = self.subject()?;
        let (image, name, facts) = match &subject {
            Subject::Latest => {
                let saved = self.last_saved.as_deref();
                let size = self
                    .last_capture
                    .as_ref()
                    .map(|shot| (shot.width, shot.height))
                    .or_else(|| {
                        self.focused_entry().map(|entry| (entry.width, entry.height))
                    })
                    .map(|(width, height)| format!("{width} × {height}"));
                (
                    self.last_render.clone().or_else(|| {
                        let id = self.focused_entry()?.id;
                        self.history_thumbs.get(&id).cloned()
                    }),
                    saved.map_or_else(|| language::tr_text("Latest screenshot"), file_name),
                    [
                        size,
                        self.focused_entry().map(|entry| {
                            format!("{} · {}", entry.format_name(), file_size(entry.bytes))
                        }),
                        Some(if saved.is_some() { "saved" } else { "not saved" }.to_owned()),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · "),
                )
            }
            Subject::Saved(entry) => (
                self.history_thumbs.get(&entry.id).cloned(),
                file_name(&entry.path),
                [
                    self.history_lengths.get(&entry.id).map(|length| clock(*length)),
                    Some(format!("{} × {}", entry.width, entry.height)),
                    Some(entry.format_name().to_owned()),
                    Some(file_size(entry.bytes)),
                    Some(age(&entry.created_at)),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · "),
            ),
        };
        let window = self.focused_entry().and_then(|entry| {
            let details = &entry.details;
            let known: Vec<_> = [details.app.as_str(), details.title.as_str()]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect();
            (!known.is_empty()).then(|| known.join(" · "))
        });
        let actions = match &subject {
            Subject::Latest => self.latest_actions(page, cx),
            Subject::Saved(entry) => self.saved_actions(entry, page, cx),
        };
        let picture = div()
            .flex_none()
            .rounded(px(theme::current(cx).radius))
            .bg(colors.background)
            .border_1()
            .border_color(colors.border)
            .overflow_hidden()
            .map(|view| {
                if side {
                    view.w_full().h(px(140.))
                } else {
                    view.w(px(150.)).h(px(96.))
                }
            })
            .children(image.map(|render| {
                img(render).size_full().object_fit(gpui::ObjectFit::Contain)
            }));
        let text = div()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_ellipsis()
                    .child(name),
            )
            .child(hint(cx, facts).text_xs())
            .children(window.map(|window| plain_hint(cx, window).text_xs().text_ellipsis()));
        let tags = self.render_tags(cx);
        Some(if side {
            div()
                .flex_none()
                .w(px(DETAIL_WIDTH))
                .p_3()
                .rounded(px(theme::current(cx).panel_radius))
                .bg(colors.group_box)
                .border_1()
                .border_color(colors.border)
                .flex()
                .flex_col()
                .gap_3()
                .child(picture)
                .child(text)
                .children(tags)
                .child(actions)
        } else {
            div().flex().items_start().gap_3().child(picture).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(text)
                    .children(tags)
                    .child(actions),
            )
        })
    }

    fn upload_button(
        &self,
        cx: &mut Context<Self>,
        blocked: bool,
        start: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> Button {
        if self.upload_destination.is_none() {
            return ui_button(
                cx,
                "set-up-upload",
                "Set up upload",
                self.uploads_blocked(),
                false,
                cx.listener(|this, _, _, cx| this.add_destination(cx)),
            );
        }
        ui_button(
            cx,
            "upload-saved-png",
            "Upload",
            blocked || self.uploads_blocked(),
            false,
            cx.listener(move |this, _, _, cx| start(this, cx)),
        )
    }

    fn saved_actions(
        &self,
        entry: &app_core::HistoryEntry,
        page: Page,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let (id, revision) = (entry.id, self.history_revision);
        let owner = cx.entity().downgrade();
        let run = move |command| {
            move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.run_history_command(id, revision, command, cx)
            }
        };
        let recording = entry.is_recording();
        action_row()
            .child(ui_button(
                cx,
                "edit-history-file",
                if recording { "Open" } else { "Edit" },
                page.busy,
                true,
                cx.listener(run(HistoryCommand::Edit)),
            ))
            .child(ui_button(
                cx,
                "copy-history-file",
                if recording { "Copy file" } else { "Copy" },
                page.busy,
                false,
                cx.listener(run(HistoryCommand::CopyImage)),
            ))
            .child(
                more_button(cx, self.history_loading || self.history_mutating)
                    .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _, cx| {
                        image_menu(menu, &owner, id, revision, cx)
                    }),
            )
            .child(self.upload_button(cx, page.busy, move |this, cx| {
                this.run_history_command(id, revision, HistoryCommand::Upload, cx)
            }))
    }

    fn latest_actions(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.busy || self.preview_active;
        let file_blocked = blocked || self.last_saved.is_none();
        let last_saved = self.last_saved.clone();
        let notes: Vec<_> = [&self.save_status, &self.clipboard_status]
            .into_iter()
            .filter(|status| !status.is_empty())
            .map(|status| hint(cx, status.clone()).text_xs())
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                action_row()
                    .child(ui_button(
                        cx,
                        "redact-last-capture",
                        "Edit",
                        page.busy,
                        true,
                        cx.listener(|this, _, _, cx| this.open_redaction_editor(cx)),
                    ))
                    .child(ui_button(
                        cx,
                        "copy-last-capture",
                        "Copy",
                        page.busy,
                        false,
                        cx.listener(|this, _, _, cx| this.copy_last_capture(cx)),
                    ))
                    .child(self.upload_button(cx, page.busy, |this, cx| this.start_upload(cx))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .child(capture_button(
                        cx,
                        "reveal-last-capture",
                        "Show in folder",
                        self.last_saved.is_none(),
                        move |_, _, cx| {
                            if let Some(path) = &last_saved {
                                cx.reveal_path(path);
                            }
                        },
                    ))
                    .child(capture_button(
                        cx,
                        "style-last-capture",
                        "Background and effects",
                        blocked,
                        cx.listener(|this, _, _, cx| {
                            let source = match (&this.last_capture, &this.last_saved) {
                                (Some(shot), _) => StyleSource::Pixels(shot.pixels.clone()),
                                (None, Some(path)) => StyleSource::File(path.clone()),
                                (None, None) => return,
                            };
                            this.open_style_dialog(source, cx)
                        }),
                    ))
                    .child(capture_button(
                        cx,
                        "copy-last-file-path",
                        "Copy path",
                        file_blocked,
                        cx.listener(|this, _, _, cx| this.copy_last_file_path(cx)),
                    ))
                    .when(cfg!(target_os = "windows"), |view| {
                        view.child(capture_button(
                            cx,
                            "copy-last-file",
                            "Copy file",
                            file_blocked,
                            cx.listener(|this, _, _, cx| {
                                #[cfg(target_os = "windows")]
                                this.copy_last_file(cx);
                                #[cfg(not(target_os = "windows"))]
                                let _ = (this, cx);
                            }),
                        ))
                    }),
            )
            .child(self.render_save_as(blocked, cx))
            .children(notes)
    }

    fn render_save_as(&self, disabled: bool, cx: &mut Context<Self>) -> gpui::Div {
        use app_core::ExportSize;
        const SIZES: [ExportSize; 6] = [
            ExportSize::Original,
            ExportSize::Half,
            ExportSize::Quarter,
            ExportSize::Width(640),
            ExportSize::Height(480),
            ExportSize::Exact(640, 480),
        ];
        let height_only = matches!(self.export_size, ExportSize::Height(_));
        div()
            .pt_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(ui_button(
                        cx,
                        "save-capture-as",
                        "Save as…",
                        disabled,
                        false,
                        cx.listener(|this, _, _, cx| this.save_capture_as(cx)),
                    ))
                    .child(choice_menu(
                        cx,
                        ("save-as-size", 0),
                        "Size for Save as".into(),
                        [
                            "Original size",
                            "50%",
                            "25%",
                            "Set width",
                            "Set height",
                            "Exact size",
                        ]
                        .map(Into::into)
                        .to_vec(),
                        match self.export_size {
                            ExportSize::Original => 0,
                            ExportSize::Half => 1,
                            ExportSize::Quarter => 2,
                            ExportSize::Width(_) => 3,
                            ExportSize::Height(_) => 4,
                            ExportSize::Exact(_, _) => 5,
                        },
                        disabled,
                        |this, index, cx| this.choose_export_size(SIZES[index.min(5)], cx),
                    )),
            )
            .when(self.export_dimension_input.is_some(), |view| {
                view.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .children(self.export_dimension_input.iter().map(|input| {
                            div().w(px(84.)).child(
                                Input::new(input)
                                    .id("export-dimension")
                                    .aria_label(tr(if height_only {
                                        "Export height in pixels"
                                    } else {
                                        "Export width in pixels"
                                    }))
                                    .disabled(disabled),
                            )
                        }))
                        .when(self.export_height_input.is_some(), |row| row.child("×"))
                        .children(self.export_height_input.iter().map(|input| {
                            div().w(px(84.)).child(
                                Input::new(input)
                                    .id("export-height")
                                    .aria_label(tr("Export height in pixels"))
                                    .disabled(disabled),
                            )
                        }))
                        .child(hint(cx, "px")),
                )
                .child(
                    hint(
                        cx,
                        if matches!(self.export_size, ExportSize::Exact(_, _)) {
                            "May change the proportions, never enlarges"
                        } else {
                            "Keeps proportions, never enlarges"
                        },
                    )
                    .text_xs(),
                )
            })
    }

    pub(crate) fn choose_export_size(
        &mut self,
        size: app_core::ExportSize,
        cx: &mut Context<Self>,
    ) {
        self.export_size = size;
        self.export_dimension_input = None;
        self.export_height_input = None;
        cx.notify();
    }
}

fn size_facts(entry: &app_core::HistoryEntry) -> String {
    format!("{} × {} · {}", entry.width, entry.height, file_size(entry.bytes))
}

/// The label, and how much of the request was handed over while that is known.
fn upload_progress(progress: app_core::UploadProgress) -> (String, Option<f32>, Option<String>) {
    if progress.total == 0 {
        return ("Uploading…".into(), None, None);
    }
    if progress.prepared >= progress.total {
        return ("Waiting for the server…".into(), Some(100.), None);
    }
    let percent = (progress.prepared as f64 / progress.total as f64 * 100.) as f32;
    (format!("Uploading {} %", percent as u32), Some(percent), None)
}

pub(crate) fn clock(length: std::time::Duration) -> String {
    let seconds = length.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

pub(crate) fn file_size(bytes: u64) -> String {
    let megabytes = bytes as f64 / (1024. * 1024.);
    if megabytes < 1. {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{megabytes:.1} MB")
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn action_row() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap_2()
}

fn more_button(cx: &App, disabled: bool) -> Button {
    Button::new("image-more")
        .ghost()
        .small()
        .icon(ui_icon(cx, "history-more-actions", 16.))
        .accessibility_label(tr("More actions for this image"))
        .tooltip(tr("Text, QR code, file, export, remove…"))
        .disabled(disabled)
}
