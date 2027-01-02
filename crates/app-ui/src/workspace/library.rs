//! All images in one place: a picture grid and, for the chosen image, what to do with it.
use super::*;
use crate::upload_source::{CardUpload, UploadTarget};
use crate::ui::{ContextMenuExt as _, Empty, PopupMenu};
use library_rows::{Row, neighbor, row_of, rows};
use shared::timestamp::Date;
use std::ops::Range;

const CARD_WIDTH: f32 = 176.;
const THUMB_HEIGHT: f32 = 112.;
/// Fixed, because a scrolling grid would otherwise squeeze its rows.
const CARD_HEIGHT: f32 = THUMB_HEIGHT + CARD_EDGE * 2. + 46.;
/// Around the picture, and the ring of the chosen one.
const CARD_EDGE: f32 = 6.;
const GAP: f32 = 8.;
const DAY_HEIGHT: f32 = 32.;
/// Pictures in memory, unless more cards are on screen.
const MOST_PICTURES: usize = 20;
/// Entries the list keeps; the search finds older ones.
pub(crate) const MAX_HISTORY_ENTRIES: usize = 2000;
const DETAIL_WIDTH: f32 = 248.;
/// Below this content width the detail panel moves above the grid.
const SIDE_BY_SIDE: f32 = 620.;

fn side_by_side(width: f32) -> bool {
    width >= SIDE_BY_SIDE
}

/// Outside the layout, so a wide picture does not widen its card.
fn card_picture(render: Arc<gpui::RenderImage>) -> gpui::Img {
    img(render).absolute().inset_0().size_full()
}

fn columns(width: f32) -> usize {
    let grid = if side_by_side(width) {
        width - DETAIL_WIDTH - 16.
    } else {
        width
    };
    // Room for the scrollbar beside the cards.
    (grid / (CARD_WIDTH + GAP)).floor().clamp(1., 6.) as usize
}

/// What the rows were made from; they are made again when it changes.
#[derive(Clone, PartialEq)]
struct RowSource {
    revision: u64,
    entries: usize,
    ends: Option<(i64, i64)>,
    columns: usize,
    unsaved: bool,
    detail: bool,
    limit: bool,
    today: Option<Date>,
    width: gpui::Pixels,
}

pub(crate) struct LibraryGrid {
    list: gpui::ListState,
    rows: Vec<Row>,
    source: Option<RowSource>,
    /// Entries on or near the screen.
    near: Range<usize>,
}

impl Default for LibraryGrid {
    fn default() -> Self {
        Self {
            list: gpui::ListState::new(0, gpui::ListAlignment::Top, px(CARD_HEIGHT)),
            rows: Vec::new(),
            source: None,
            near: 0..MOST_PICTURES,
        }
    }
}

impl LibraryGrid {
    pub(crate) fn scroll_to_top(&self) {
        self.list.scroll_to(gpui::ListOffset::default());
    }

    #[cfg(test)]
    pub(crate) fn scroll_to_end(&self) {
        self.list.scroll_to_end();
    }

    pub(crate) fn pictures(&self, entries: usize) -> Range<usize> {
        self.near.start.min(entries)..self.near.end.min(entries)
    }

    /// Same list with other rows: the image at the top stays there.
    fn replace_rows(&mut self, rows: Vec<Row>, keep_place: bool) {
        let place = self.list.logical_scroll_top();
        let at_top = place.item_ix == 0 && place.offset_in_item == px(0.);
        let target = (keep_place && !at_top)
            .then(|| {
                let below = self.rows.get(place.item_ix..)?;
                let (skipped, entry) = below.iter().enumerate().find_map(|(index, row)| match row {
                    Row::Cards { entries, .. } if !entries.is_empty() => {
                        Some((index, entries.start))
                    }
                    _ => None,
                })?;
                let row = row_of(&rows, entry).unwrap_or(rows.len().saturating_sub(1));
                Some(gpui::ListOffset {
                    item_ix: row.saturating_sub(skipped),
                    offset_in_item: place.offset_in_item,
                })
            })
            .flatten();
        // A height for rows that were never on screen, so the scrollbar is right.
        self.list.reset_with_uniform_height(rows.len(), px(CARD_HEIGHT + GAP));
        if let Some(target) = target {
            self.list.scroll_to(target);
        }
        self.rows = rows;
    }

    /// The entries on screen, and whether the end of the list is near.
    fn on_screen(&self) -> (Range<usize>, bool) {
        let top = self.list.logical_scroll_top();
        let height = f32::from(self.list.viewport_bounds().size.height);
        let mut covered = -f32::from(top.offset_in_item);
        let (mut first, mut end) = (None, 0);
        for (index, row) in self.rows.iter().enumerate().skip(top.item_ix) {
            if covered >= height {
                return (first.unwrap_or(0)..end, index + 2 >= self.rows.len());
            }
            covered += match row {
                Row::Cards { entries, .. } => {
                    if !entries.is_empty() {
                        first.get_or_insert(entries.start);
                        end = entries.end;
                    }
                    CARD_HEIGHT + GAP
                }
                Row::Day(_) => DAY_HEIGHT,
                Row::Detail | Row::Limit => {
                    self.list.bounds_for_item(index).map_or(0., |b| f32::from(b.size.height))
                }
            };
        }
        // Without a height nothing was shown yet.
        (first.unwrap_or(0)..end, height > 0.)
    }
}

/// Where the chosen image and its actions are.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Beside,
    Above,
    /// The latest capture alone, as large as the window allows.
    Alone,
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
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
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
    #[cfg(target_os = "windows")]
    let sound = app.history_entries.iter().any(|entry| entry.id == id && entry.is_sound());
    let recording_groups: [&[(&'static str, HistoryCommand, bool)]; 4] = [
        &[
            ("Open in default app", HistoryCommand::Open, false),
            #[cfg(target_os = "windows")]
            ("Trim or convert…", HistoryCommand::Trim, blocked || sound || app.cutting.is_some()),
            ("Upload file", HistoryCommand::Upload, upload_blocked),
        ],
        &[("Copy SHA-256", HistoryCommand::Hash, tools_blocked)],
        &[
            ("Show in folder", HistoryCommand::Reveal, false),
            #[cfg(target_os = "windows")]
            ("Copy file", HistoryCommand::CopyFile, blocked),
            ("Copy file path", HistoryCommand::CopyPath, blocked),
        ],
        &[
            ("Remove from library", HistoryCommand::Remove, blocked),
            #[cfg(target_os = "windows")]
            ("Move to the Recycle Bin…", HistoryCommand::Recycle, blocked),
        ],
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
            #[cfg(target_os = "windows")]
            ("Move to the Recycle Bin…", HistoryCommand::Recycle, blocked),
        ],
    ];
    let groups = if recording { recording_groups } else { image_groups };
    let mut menu = menu.min_w(px(210.));
    let entry = |label: &'static str, command: HistoryCommand, disabled: bool| {
        let owner = owner.clone();
        PopupMenuItem::new(tr(label)).disabled(disabled).on_click(move |_, _, cx| {
            owner
                .update(cx, |this, cx| this.run_history_command(id, revision, command, cx))
                .ok();
        })
    };
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            menu = menu.separator();
        }
        for (label, command, disabled) in group.iter().copied() {
            menu = menu.item(entry(label, command, disabled));
            if matches!(command, HistoryCommand::Style) {
                let title = tr("Change a copy");
                menu = menu.submenu_with_icon(None, title, window, cx, |menu, _, _| {
                    ImageChange::ALL.into_iter().fold(menu, |menu, kind| {
                        menu.item(entry(kind.label(), HistoryCommand::Change(kind), busy))
                    })
                });
            }
        }
    }
    menu
}

/// What makes new images from all chosen ones.
fn selection_menu(
    menu: PopupMenu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    count: usize,
    revision: u64,
) -> PopupMenu {
    let kinds = [ImageChange::Resize, ImageChange::Convert, ImageChange::Watermark];
    let menu = kinds.into_iter().fold(menu.min_w(px(210.)), |menu, kind| {
        let owner = owner.clone();
        menu.item(PopupMenuItem::new(tr(kind.label())).on_click(move |_, _, cx| {
            owner.update(cx, |this, cx| this.change_chosen_images(kind, revision, cx)).ok();
        }))
    });
    let owner = owner.clone();
    menu.separator().item(
        PopupMenuItem::new(tr("Compare two images…")).disabled(count != 2).on_click(
            move |_, _, cx| {
                owner.update(cx, |this, cx| this.compare_chosen_images(revision, cx)).ok();
            },
        ),
    )
}

/// The rarer actions for the capture of this session.
fn latest_menu(menu: PopupMenu, owner: &gpui::WeakEntity<CaptureWorkspace>, cx: &App) -> PopupMenu {
    let Some(app) = owner.upgrade() else {
        return menu;
    };
    let app = app.read(cx);
    let blocked = app.busy() || app.preview_active;
    let unsaved = app.last_saved.is_none();
    type Run = fn(&mut CaptureWorkspace, &mut Context<CaptureWorkspace>);
    let items: &[(&'static str, bool, Run)] = &[
        ("Background and effects…", blocked, |this, cx| {
            let source = match (&this.last_capture, &this.last_saved) {
                (Some(shot), _) => StyleSource::Pixels(shot.pixels.clone()),
                (None, Some(path)) => StyleSource::File(path.clone()),
                (None, None) => return,
            };
            this.open_style_dialog(source, cx)
        }),
        ("Resize…", blocked, |this, cx| this.change_latest(ImageChange::Resize, cx)),
        ("Convert…", blocked, |this, cx| this.change_latest(ImageChange::Convert, cx)),
        ("Split into parts…", blocked, |this, cx| this.change_latest(ImageChange::Split, cx)),
        ("Watermark…", blocked, |this, cx| this.change_latest(ImageChange::Watermark, cx)),
        ("Show in folder", unsaved, |this, cx| {
            if let Some(path) = &this.last_saved {
                cx.reveal_path(path);
            }
        }),
        #[cfg(target_os = "windows")]
        ("Copy file", blocked || unsaved, |this, cx| this.copy_last_file(cx)),
        ("Copy file path", blocked || unsaved, |this, cx| this.copy_last_file_path(cx)),
    ];
    items.iter().fold(menu.min_w(px(210.)), |menu, (label, disabled, run)| {
        let (owner, run) = (owner.clone(), *run);
        menu.item(PopupMenuItem::new(tr(*label)).disabled(*disabled).on_click(move |_, _, cx| {
            owner.update(cx, run).ok();
        }))
    })
}

impl CaptureWorkspace {
    /// Makes the rows for this width and follows the scrolling: pictures come and go with it, and
    /// the next page is read near the end.
    pub(super) fn prepare_library_grid(&mut self, width: f32, cx: &mut Context<Self>) {
        self.grid_columns = columns(width);
        let today = app_core::local_time(None).map(|now| now.date());
        let entries = &self.history_entries;
        let source = RowSource {
            revision: self.history_revision,
            entries: entries.len(),
            ends: entries.first().zip(entries.last()).map(|(first, last)| (first.id, last.id)),
            columns: self.grid_columns,
            unsaved: self.unsaved_latest(),
            detail: !side_by_side(width) && self.subject().is_some(),
            limit: self.history_has_more && entries.len() >= MAX_HISTORY_ENTRIES,
            today,
            width: self.library_grid.list.viewport_bounds().size.width,
        };
        if self.library_grid.source.as_ref() != Some(&source) {
            let mut made = Vec::new();
            made.extend(source.detail.then_some(Row::Detail));
            let days = entries.iter().map(|entry| {
                app_core::local_time(Some(&entry.created_at)).map(|time| time.date())
            });
            made.extend(rows(days, today.filter(|_| source.unsaved), source.columns));
            made.extend(source.limit.then_some(Row::Limit));
            let same_list = self
                .library_grid
                .source
                .as_ref()
                .is_some_and(|before| before.revision == source.revision);
            self.library_grid.replace_rows(made, same_list);
            self.library_grid.source = Some(source);
        }
        let (shown, end) = self.library_grid.on_screen();
        // One row above, so turning back does not show an empty one.
        let start = shown.start.saturating_sub(self.grid_columns);
        let near = start..shown.end.max(start + MOST_PICTURES);
        let more = end && self.history_has_more && self.history_append.is_none();
        if near != self.library_grid.near || more {
            self.library_grid.near = near;
            let owner = cx.entity().downgrade();
            cx.defer(move |cx| {
                owner
                    .update(cx, |this, cx| {
                        this.follow_history_scroll(cx);
                        if more {
                            this.load_more_history(cx);
                        }
                    })
                    .ok();
            });
        }
    }

    /// A tag that is being typed never lands on another image.
    pub(super) fn close_tags_input(&mut self) {
        if let Some((id, ..)) = &self.tags_input {
            let id = *id;
            let shown = self.page == ControlPage::History
                && self.focused_entry().is_some_and(|entry| entry.id == id);
            if !shown {
                self.tags_input = None;
            }
        }
    }

    fn open_tags_input(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::{InputEvent, InputState};
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr("New tag"))
                .validate(|value, _| value.len() <= 160 && !value.chars().any(char::is_control))
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let events = cx.subscribe_in(&input, window, move |this, input, event, window, cx| {
            let stay = matches!(event, InputEvent::PressEnter { .. });
            if !stay && !matches!(event, InputEvent::Blur) {
                return;
            }
            let typed = input.read(cx).value().trim().to_owned();
            if typed.is_empty() {
                this.tags_input = None;
                if stay {
                    window.focus(&this.grid_focus, cx);
                }
                cx.notify();
            } else if this.change_tags(id, |tags| tags.extend([typed]), cx) {
                input.update(cx, |input, cx| input.set_value("", window, cx));
                if !stay {
                    this.tags_input = None;
                }
            }
        });
        self.tags_input = Some((id, input, events));
        cx.notify();
    }

    /// Shows the change at once and takes it back when it could not be saved. False while another
    /// change is being saved.
    fn change_tags(
        &mut self,
        id: i64,
        change: impl FnOnce(&mut Vec<String>),
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(database) = self.history_database.clone().filter(|_| !self.tags_saving) else {
            return false;
        };
        let Some(entry) = self.history_entries.iter_mut().find(|entry| entry.id == id) else {
            return false;
        };
        let before = entry.details.tags.clone();
        let mut tags = tag_list(&before);
        change(&mut tags);
        let tags = tags.join(", ");
        entry.details.tags = tags.as_str().into();
        self.tags_saving = true;
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn(async move { app_core::set_capture_tags(&database, id, &tags) })
                .await;
            this.update(cx, |this, cx| {
                this.tags_saving = false;
                let (tags, status) = match saved {
                    Ok(tags) => (tags, "Tags saved".into()),
                    Err(error) => (before, format!("Tags not saved: {error:#}")),
                };
                if let Some(entry) = this.history_entries.iter_mut().find(|entry| entry.id == id) {
                    entry.details.tags = tags;
                }
                this.history_action_status = status;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
        true
    }

    fn render_tags(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let entry = self.focused_entry()?;
        let id = entry.id;
        let colors = cx.theme().colors;
        let radius = px(theme::current(cx).radius);
        let typing = self.tags_input.as_ref().filter(|(open, ..)| *open == id);
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .children(tag_list(&entry.details.tags).into_iter().enumerate().map(
                    |(index, tag)| {
                        div()
                            .max_w_full()
                            .pl_2()
                            .flex()
                            .items_center()
                            .rounded(radius)
                            .bg(colors.button)
                            .text_xs()
                            .child(div().min_w_0().text_ellipsis().child(tag.clone()))
                            .child(
                                Button::new(("remove-image-tag", index))
                                    .ghost()
                                    .xsmall()
                                    .icon(crate::ui::IconName::Close)
                                    .accessibility_label(tr(format!("Remove tag {tag}")))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change_tags(id, |tags| tags.retain(|t| *t != tag), cx);
                                    })),
                            )
                    },
                ))
                .child(match typing {
                    Some((_, input, _)) => div()
                        .w(px(120.))
                        .child(Input::new(input).id("image-tag").small().aria_label(tr("New tag")))
                        .into_any_element(),
                    None => Button::new("add-image-tag")
                        .ghost()
                        .xsmall()
                        .label(tr("+ Tag"))
                        .on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.open_tags_input(id, window, cx)
                            }),
                        )
                        .into_any_element(),
                }),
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

    /// Moves to the image `next` finds from the current one, and scrolls to it.
    fn move_focus(
        &mut self,
        next: impl FnOnce(&[Row], usize) -> usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !self.grid_focus.is_focused(window) || self.history_entries.is_empty() {
            cx.propagate();
            return;
        }
        let current = self
            .focused_entry()
            .map(|entry| entry.id)
            .and_then(|id| self.history_entries.iter().position(|entry| entry.id == id));
        let next = match current {
            Some(index) => {
                next(&self.library_grid.rows, index).min(self.history_entries.len() - 1)
            }
            None => 0,
        };
        self.focus_entry(self.history_entries[next].id, cx);
        if let Some(row) = row_of(&self.library_grid.rows, next) {
            // The day above the first row of a day belongs to it.
            let heading = row > 0 && matches!(self.library_grid.rows[row - 1], Row::Day(_));
            let top = self.library_grid.list.logical_scroll_top().item_ix;
            self.library_grid
                .list
                .scroll_to_reveal_item(if heading && row <= top + 1 { row - 1 } else { row });
        }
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
        // Nothing saved yet: the capture itself gets the room of the empty grid.
        let alone = side && self.has_latest() && !self.searching() && self.history_entries.is_empty();
        if alone && let Some(detail) = self.render_detail(page, Place::Alone, cx) {
            return detail;
        }
        let detail = side.then(|| self.render_detail(page, Place::Beside, cx)).flatten();
        let status = (!self.history_status.is_empty()
            && (nothing || !self.history_loading))
            .then(|| hint(cx, self.history_status.clone()).text_xs());
        let grid = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .gap_3()
            .when(!self.history_selected.is_empty(), |view| {
                view.child(self.render_library_selection(page, cx))
            })
            .children(status)
            .map(|view| match nothing {
                true if self.history_loading => view,
                true => view.child(self.render_empty(cx)),
                false => view.child(self.render_grid(page, cx)),
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_1()
            .min_h_0()
            .child(self.render_library_bar(page, cx))
            .child(div().flex_1().min_h_0().flex().gap_4().child(grid).children(detail.map(
                |detail| {
                    div()
                        .id("image-detail")
                        .flex_none()
                        .h_full()
                        .pb_3()
                        .overflow_y_scroll()
                        .child(detail)
                },
            )))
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

    fn searching(&self) -> bool {
        !self.history_query.trim().is_empty()
            || self.history_filter != app_core::HistoryFilter::All
    }

    fn render_empty(&self, cx: &App) -> impl IntoElement + use<> {
        let searching = self.searching();
        Empty::new(
            ui_icon(cx, if searching { "search-commands" } else { "capture-options" }, 22.),
            tr(if searching { "No matching images" } else { "No screenshots yet" }),
            tr(if searching {
                "Try another word or show all images."
            } else {
                "Choose one of the ways to capture above. You can also drop an image here."
            }),
        )
        .py_12()
    }

    fn render_grid(&self, page: Page, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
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
            .on_action(cx.listener(|this, _: &PreviousImage, window, cx| {
                this.move_focus(|_, index| index.saturating_sub(1), window, cx)
            }))
            .on_action(cx.listener(|this, _: &NextImage, window, cx| {
                this.move_focus(|_, index| index + 1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ImageAbove, window, cx| {
                this.move_focus(|rows, index| neighbor(rows, index, false), window, cx)
            }))
            .on_action(cx.listener(|this, _: &ImageBelow, window, cx| {
                this.move_focus(|rows, index| neighbor(rows, index, true), window, cx)
            }))
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                gpui::list(
                    self.library_grid.list.clone(),
                    cx.processor(move |this, index, _, cx| this.render_row(index, page, cx)),
                )
                .size_full()
                // Room for the scrollbar beside the cards.
                .pr(px(GAP)),
            )
            .vertical_scrollbar(&self.library_grid.list)
    }

    fn render_row(&self, index: usize, page: Page, cx: &mut Context<Self>) -> gpui::AnyElement {
        let colors = cx.theme().colors;
        match self.library_grid.rows.get(index).cloned() {
            None => gpui::Empty.into_any_element(),
            Some(Row::Detail) => {
                div().pb_3().children(self.render_detail(page, Place::Above, cx)).into_any_element()
            }
            Some(Row::Day(day)) => {
                let today = app_core::local_time(None).map(|now| now.date());
                div()
                    .h(px(DAY_HEIGHT))
                    .pb_2()
                    .flex()
                    .items_end()
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(colors.muted_foreground)
                    .child(day_name(day, today))
                    .into_any_element()
            }
            Some(Row::Limit) => hint(
                cx,
                format!("The newest {MAX_HISTORY_ENTRIES} are shown. Search finds older images."),
            )
            .py_3()
            .text_xs()
            .into_any_element(),
            Some(Row::Cards { unsaved, entries }) => {
                let focused = self.focused_entry().map(|entry| entry.id);
                div()
                    // Otherwise the row grows with its widest name.
                    .w_full()
                    .pb(px(GAP))
                    .grid()
                    .grid_cols(self.grid_columns as u16)
                    .gap(px(GAP))
                    .children(unsaved.then(|| self.render_unsaved_card(cx)))
                    .children(self.history_entries.get(entries).unwrap_or_default().iter().map(
                        |entry| {
                            self.render_library_card(entry, focused == Some(entry.id), page, cx)
                        },
                    ))
                    .into_any_element()
            }
        }
    }

    fn card_frame(&self, focused: bool, cx: &App) -> gpui::Div {
        let theme = theme::current(cx);
        let colors = cx.theme().colors;
        div()
            .min_w_0()
            .h(px(CARD_HEIGHT))
            .flex()
            .flex_col()
            .p(px(CARD_EDGE - 2.))
            .rounded(px(theme.panel_radius + 2.))
            .border_2()
            .border_color(if focused {
                gpui::Hsla::from(rgb(theme.capture))
            } else {
                gpui::transparent_black()
            })
            .cursor_pointer()
            .hover(|card| card.bg(colors.button))
    }

    fn render_unsaved_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors;
        let corner = px(theme::current(cx).radius);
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
                    .rounded(corner)
                    .overflow_hidden()
                    .bg(colors.group_box)
                    .relative()
                    .children(self.last_render.clone().map(|render| {
                        card_picture(render).rounded(corner).object_fit(gpui::ObjectFit::Cover)
                    }))
                    .children(self.last_capture.as_ref().and_then(|shot| {
                        let target = UploadTarget::Pixels(Arc::downgrade(&shot.pixels));
                        self.render_card_upload(&target, cx)
                    })),
            )
            .child(
                div()
                    .px_1()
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
        // Only what plays needs a mark; other formats are in the detail panel.
        let badge = recording.then(|| match self.history_lengths.get(&id) {
            Some(length) => format!("{} · {}", entry.format_name(), clock(*length)),
            None => entry.format_name().to_owned(),
        });
        let name = file_name(&entry.path);
        let (title, below) = card_texts(entry);
        let copy_label = if recording { "Copy file" } else { "Copy" };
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
                    .rounded(px(theme.radius))
                    .overflow_hidden()
                    .bg(colors.group_box)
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
                                card_picture(render)
                                    .rounded(px(theme.radius))
                                    .object_fit(gpui::ObjectFit::Cover)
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
                                view.opacity(0.).group_hover(group.clone(), |view| view.opacity(1.))
                            })
                            .child(
                                crate::ui::Checkbox::new("select-history-entry")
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
                    .when(!selecting, |view| {
                        view.child(
                            div()
                                .absolute()
                                .top_1()
                                .right_1()
                                .rounded(px(theme.radius))
                                .bg(colors.group_box)
                                .opacity(0.)
                                .group_hover(group, |view| view.opacity(1.))
                                .child(
                                    Button::new("card-copy")
                                        .ghost()
                                        .xsmall()
                                        .icon(ui_icon(cx, "card-copy", 14.))
                                        .accessibility_label(tr(copy_label))
                                        .tooltip(tr(copy_label))
                                        .disabled(page.busy)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.run_history_command(
                                                id,
                                                revision,
                                                HistoryCommand::CopyImage,
                                                cx,
                                            );
                                        })),
                                ),
                        )
                    })
                    .map(|view| match (upload, badge) {
                        (Some(upload), _) => view.child(upload),
                        (None, None) => view,
                        (None, Some(badge)) => view.child(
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
                    .pl_1()
                    .py_1()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_ellipsis().child(title))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(colors.muted_foreground)
                                    .text_ellipsis()
                                    .child(below),
                            ),
                    )
                    .child(
                        Button::new("history-more-actions")
                            .ghost()
                            .small()
                            .accessibility_label(tr("More actions"))
                            .icon(ui_icon(cx, "history-more-actions", 16.))
                            .disabled(self.history_loading || self.history_mutating)
                            .dropdown_menu(move |menu, window, cx| {
                                image_menu(menu, &menu_owner, id, revision, window, cx)
                            }),
                    ),
            )
            .when(page.busy, |card| card.cursor_default())
            .context_menu(move |menu, window, cx| {
                image_menu(menu, &context_owner, id, revision, window, cx)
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
                    crate::ui::Progress::new("card-upload-progress").value(percent)
                }))
                .when_some(error, |view, error| {
                    view.tooltip(move |window, cx| {
                        crate::ui::Tooltip::new(tr(error.clone())).build(window, cx)
                    })
                }),
        )
    }

    fn render_library_selection(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let colors = cx.theme().colors;
        let revision = self.history_revision;
        let blocked = page.busy || self.history_loading;
        #[cfg(target_os = "windows")]
        let recycle = Some(quiet_button(
            cx,
            "recycle-history-selection",
            "Move to the Recycle Bin…",
            blocked,
            false,
            cx.listener(move |this, _, _, cx| {
                if this.history_revision == revision {
                    this.ask_to_recycle(this.history_selected.clone(), cx);
                }
            }),
        ));
        #[cfg(not(target_os = "windows"))]
        let recycle: Option<Button> = None;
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
                "select-history-page",
                // More than this cannot be handled at once.
                if self.history_entries.len() > 20 { "Select the newest 20" } else { "Select all" },
                self.history_loading || self.history_mutating,
                false,
                cx.listener(move |this, _, _, cx| this.select_history_page(revision, cx)),
            ))
            .child(quiet_button(
                cx,
                "export-history-selection",
                "Export…",
                blocked,
                false,
                cx.listener(move |this, _, _, cx| this.export_selected_history(revision, cx)),
            ))
            .when(self.can_combine(), |view| {
                view.children(
                    [
                        ("combine-side-by-side", "Combine side by side", true),
                        ("combine-stacked", "Combine one below the other", false),
                    ]
                    .map(|(id, label, horizontal)| {
                        quiet_button(
                            cx,
                            id,
                            label,
                            blocked || self.output_directory.is_none(),
                            false,
                            cx.listener(move |this, _, _, cx| {
                                this.combine_selected_images(horizontal, revision, cx)
                            }),
                        )
                    }),
                )
            })
            .when_some(self.chosen_images().map(|images| images.len()), |view, count| {
                let owner = cx.entity().downgrade();
                let blocked = blocked || self.output_directory.is_none();
                view.child(
                    Button::new("change-history-selection")
                        .ghost()
                        .small()
                        .label(tr("Change copies"))
                        .dropdown_caret(true)
                        .disabled(blocked)
                        .dropdown_menu(move |menu, _, _| selection_menu(menu, &owner, count, revision)),
                )
            })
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
            .children(recycle)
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

    fn render_detail(
        &self,
        page: Page,
        place: Place,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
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
                    language::tr_text("Latest screenshot"),
                    [
                        saved.map(file_name),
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
                card_texts(entry).0.to_string(),
                [
                    // Unless the title above is the name already.
                    Some(file_name(&entry.path)).filter(|name| *name != card_texts(entry).0),
                    self.history_lengths.get(&entry.id).map(|length| clock(*length)),
                    (!entry.is_sound()).then(|| format!("{} × {}", entry.width, entry.height)),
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
            let known: Vec<_> = [&*details.app, &*details.title]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect();
            // The title above says it already, unless this is the latest capture.
            (!known.is_empty() && matches!(subject, Subject::Latest)).then(|| known.join(" · "))
        });
        let actions = match &subject {
            Subject::Latest => self.latest_actions(page, cx),
            Subject::Saved(entry) => self.saved_actions(entry, page, cx),
        };
        let picture = div()
            .rounded(px(theme::current(cx).panel_radius))
            .bg(colors.group_box)
            .overflow_hidden()
            .map(|view| match place {
                Place::Beside => view.flex_none().w_full().h(px(150.)),
                Place::Above => view.flex_none().w(px(150.)).h(px(96.)),
                Place::Alone => view.flex_1().min_w_0().h_full().p_4(),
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
                    .map(|name| if place == Place::Alone { name.text_lg() } else { name.text_sm() })
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_ellipsis()
                    .child(name),
            )
            .child(hint(cx, facts).text_xs())
            .children(window.map(|window| plain_hint(cx, window).text_xs().text_ellipsis()));
        let tags = self.render_tags(cx);
        let column = |width: f32| div().flex_none().w(px(width)).flex().flex_col().gap_3();
        Some(match place {
            Place::Beside => {
                column(DETAIL_WIDTH).child(picture).child(text).children(tags).child(actions)
            }
            Place::Above => div().flex().items_start().gap_3().child(picture).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(text)
                    .children(tags)
                    .child(actions),
            ),
            Place::Alone => div().flex_1().min_h_0().pb_4().flex().gap_5().child(picture).child(
                // It scrolls in a low window; `my_auto` centers it otherwise.
                div()
                    .id("image-detail")
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .child(
                        column(DETAIL_WIDTH)
                            .my_auto()
                            .child(text)
                            .children(tags)
                            .child(actions)
                            .children(self.render_only_in_memory(cx)),
                    ),
            ),
        })
    }

    /// Says that the capture will be gone, and offers to keep the coming ones.
    fn render_only_in_memory(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        self.unsaved_latest().then(|| {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap_2()
                .child(
                    hint(cx, "This image is only in memory. The next screenshot replaces it.")
                        .text_xs(),
                )
                .children((self.output_profile == CaptureOutputProfile::CopyOnly).then(|| {
                    quiet_button(
                        cx,
                        "save-from-now-on",
                        "Save every screenshot from now on",
                        self.busy() || self.preview_active,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.choose_output_profile(CaptureOutputProfile::SaveAndCopy, cx)
                        }),
                    )
                }))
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
        action_grid(
            ui_button(
                cx,
                "edit-history-file",
                if recording { "Open" } else { "Edit" },
                page.busy,
                true,
                cx.listener(run(HistoryCommand::Edit)),
            ),
            [
                Some(ui_button(
                    cx,
                    "copy-history-file",
                    if recording { "Copy file" } else { "Copy" },
                    page.busy,
                    false,
                    cx.listener(run(HistoryCommand::CopyImage)),
                ).into_any_element()),
                Some(self.upload_button(cx, page.busy, move |this, cx| {
                    this.run_history_command(id, revision, HistoryCommand::Upload, cx)
                }).into_any_element()),
                (!recording).then(|| ui_button(
                    cx,
                    "pin-history-file",
                    "Pin",
                    self.quitting,
                    false,
                    cx.listener(run(HistoryCommand::Pin)),
                ).into_any_element()),
                Some(more_button(cx, self.history_loading || self.history_mutating)
                    .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, window, cx| {
                        image_menu(menu, &owner, id, revision, window, cx)
                    }).into_any_element()),
            ],
        )
    }

    fn latest_actions(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.busy || self.preview_active;
        let owner = cx.entity().downgrade();
        let notes: Vec<_> = [&self.save_status, &self.clipboard_status]
            .into_iter()
            .filter(|status| !status.is_empty())
            .map(|status| hint(cx, status.clone()).text_xs())
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(action_grid(
                ui_button(
                    cx,
                    "redact-last-capture",
                    "Edit",
                    page.busy,
                    true,
                    cx.listener(|this, _, _, cx| this.open_redaction_editor(cx)),
                ),
                [
                    Some(ui_button(
                        cx,
                        "copy-last-capture",
                        "Copy",
                        page.busy,
                        false,
                        cx.listener(|this, _, _, cx| this.copy_last_capture(cx)),
                    ).into_any_element()),
                    Some(self.upload_button(cx, page.busy, |this, cx| this.start_upload(cx)).into_any_element()),
                    Some(ui_button(
                        cx,
                        "pin-last-capture",
                        "Pin",
                        self.quitting,
                        false,
                        cx.listener(|this, _, _, cx| this.pin_latest(cx)),
                    ).into_any_element()),
                    Some(more_button(cx, false)
                        .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, _, cx| {
                            latest_menu(menu, &owner, cx)
                        }).into_any_element()),
                ],
            ))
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
    if entry.is_sound() {
        return file_size(entry.bytes);
    }
    format!("{} × {}", entry.width, entry.height)
}

/// The window it shows and the time; without a known window the time and the size.
fn card_texts(entry: &app_core::HistoryEntry) -> (gpui::SharedString, gpui::SharedString) {
    let time = app_core::local_time(Some(&entry.created_at))
        .map(|time| format!("{:02}:{:02}", time.hour(), time.minute()));
    let details = &entry.details;
    let known: Vec<_> = [&*details.app, &*details.title]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect();
    let name = file_name(&entry.path);
    match time {
        Some(time) if !known.is_empty() => (known.join(" · ").into(), time.into()),
        // Names the app gave say nothing but the time; others were chosen by somebody.
        Some(time) => {
            let kind = ["Screenshot", "Recording"].into_iter().find(|kind| {
                name.strip_prefix(kind).is_some_and(|rest| rest.starts_with([' ', '-', '_']))
            });
            match kind {
                Some(kind) => (format!("{} {time}", tr(kind)).into(), size_facts(entry).into()),
                None => (name.into(), time.into()),
            }
        }
        None => (name.into(), size_facts(entry).into()),
    }
}

fn tag_list(tags: &str) -> Vec<String> {
    tags.split(',').map(str::trim).filter(|tag| !tag.is_empty()).map(str::to_owned).collect()
}

fn day_name(day: Option<Date>, today: Option<Date>) -> gpui::SharedString {
    const WEEKDAYS: [&str; 7] =
        ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let Some(day) = day else {
        return tr("Unknown date");
    };
    if Some(day) == today {
        return tr("Today");
    }
    if today.and_then(|today| today.yesterday().ok()) == Some(day) {
        return tr("Yesterday");
    }
    let weekday = usize::from(day.weekday().to_monday_zero_offset().unsigned_abs());
    language::weekday_and_date(WEEKDAYS[weekday], day).into()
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
    } else if megabytes < 1024. {
        format!("{megabytes:.1} MB")
    } else {
        format!("{:.1} GB", megabytes / 1024.)
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// The main action over the full width and the others below it, two in a row.
fn action_grid(main: Button, others: [Option<gpui::AnyElement>; 4]) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(main.w_full())
        .child(
            div()
                .grid()
                .grid_cols(2)
                .gap_2()
                .children(others.into_iter().flatten().map(|button| div().flex().flex_col().child(button))),
        )
}

fn more_button(_: &App, disabled: bool) -> Button {
    Button::new("image-more")
        .small()
        .label(tr("More"))
        .dropdown_caret(true)
        .accessibility_label(tr("More actions for this image"))
        .tooltip(tr("Text, QR code, file, export, remove…"))
        .disabled(disabled)
}
