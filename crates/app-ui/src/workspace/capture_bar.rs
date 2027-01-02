//! Above every page: the ways to capture, and what happens with a capture afterwards.
use super::nav::capture_menu;
use super::*;
use crate::ui::{ContextMenuExt as _, PopupMenu};

const TILE: f32 = 92.;
const MORE: f32 = 40.;
const GAP: f32 = 6.;
/// The main tile, measured in others.
const MAIN: f32 = 1.6;

/// The most useful first: a narrow window leaves out the last ones, which the menu has as well.
const TILES: &[(&str, Cmd, &str)] = &[
    ("new-capture", Cmd::NewScreenshot, "New screenshot"),
    ("capture-region", Cmd::Region, "Region"),
    ("capture-window", Cmd::PickWindow, "Window"),
    ("capture-display", Cmd::PickDisplay, "Display"),
    #[cfg(target_os = "windows")]
    ("capture-scroll", Cmd::ScrollCapture, "Scrolling"),
    #[cfg(target_os = "windows")]
    ("capture-video", Cmd::RecordVideo, "Video"),
];

fn tile_height(low: bool) -> f32 {
    if low { 34. } else { 60. }
}

fn tiles_that_fit(width: f32) -> usize {
    let others = (width - MORE - TILE * MAIN - GAP) / (TILE + GAP);
    (others.floor().max(1.) as usize + 1).min(TILES.len())
}

/// The row of settings a command follows, if it has one of its own.
fn task_of(cmd: Cmd) -> Option<usize> {
    match cmd {
        Cmd::NewScreenshot => Some(2),
        Cmd::Region => Some(1),
        _ => None,
    }
}

/// What applies to this way of capturing alone, for those who want more than one click.
fn tile_menu(
    menu: PopupMenu,
    owner: &gpui::WeakEntity<CaptureWorkspace>,
    cmd: Cmd,
    cx: &App,
) -> PopupMenu {
    type Choose = fn(&mut CaptureWorkspace, usize, usize, &mut Context<CaptureWorkspace>);
    let Some(app) = owner.upgrade() else {
        return menu;
    };
    let app = app.read(cx);
    let mut menu = commands(menu.min_w(px(230.)), owner, &[cmd], cx);
    let delayed: &[Cmd] = match cmd {
        Cmd::Region => &[Cmd::DelayedRegion, Cmd::LastRegion, Cmd::ExactRegion],
        #[cfg(target_os = "windows")]
        Cmd::PickWindow => &[Cmd::DelayedWindow],
        #[cfg(target_os = "windows")]
        Cmd::PickDisplay => &[Cmd::PrimaryDisplay, Cmd::AllDisplays, Cmd::DelayedDisplay],
        #[cfg(not(target_os = "windows"))]
        Cmd::PickDisplay => &[Cmd::PrimaryDisplay, Cmd::AllDisplays],
        #[cfg(target_os = "windows")]
        Cmd::RecordVideo => &[Cmd::RecordGif, Cmd::RecordSound],
        _ => &[],
    };
    menu = commands(menu, owner, delayed, cx);
    if let Some(task) = task_of(cmd) {
        let blocked = app.busy() || app.preview_active || app.output_directory.is_none();
        let choices = |menu: PopupMenu, labels: Vec<gpui::SharedString>, selected, choose: Choose| {
            labels.into_iter().enumerate().fold(menu, |menu, (index, label)| {
                let owner = owner.clone();
                menu.item(
                    PopupMenuItem::new(label)
                        .checked(index == selected)
                        .disabled(blocked)
                        .on_click(move |_, _, cx| {
                            owner.update(cx, |this, cx| choose(this, task, index, cx)).ok();
                        }),
                )
            })
        };
        menu = choices(
            menu.separator().label(tr("After this capture")),
            OUTPUT_CHOICES.map(tr).to_vec(),
            output_choice(app.output_task_profiles[task]),
            CaptureWorkspace::choose_output_task_profile,
        );
        if !app.upload_named.is_empty() {
            let wanted = &app.upload_task_defaults[task];
            let names: Vec<_> = app.upload_named.iter().map(|entry| entry.name()).collect();
            let selected = names
                .iter()
                .position(|name| !wanted.is_empty() && name == wanted)
                .map_or(0, |index| index + 1);
            menu = choices(
                menu.separator().label(tr("Upload to")),
                std::iter::once(tr("Current destination"))
                    .chain(names.into_iter().map(|name| name.to_owned().into()))
                    .collect(),
                selected,
                CaptureWorkspace::choose_upload_task_default,
            );
        }
    }
    let section = match cmd {
        #[cfg(target_os = "windows")]
        Cmd::RecordVideo => SettingsSection::Recording,
        _ => SettingsSection::Shortcuts,
    };
    commands(menu.separator(), owner, &[Cmd::Settings(section)], cx)
}

impl CaptureWorkspace {
    pub(super) fn render_capture_bar(
        &self,
        page: Page,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(10.))
            .children(self.parts.as_ref().map(|parts| {
                let size = gpui::StyleRefinement::default()
                    .flex_none()
                    .w(px(page.width))
                    .h(px(tile_height(self.tile_room.1)));
                part::show(&parts.tiles, size, window)
            }))
            .child(self.render_after_capture(cx))
    }

    pub(super) fn render_tiles(&self, cx: &mut Context<Self>) -> gpui::Div {
        let (width, low) = self.tile_room;
        let radius = px(theme::current(cx).panel_radius);
        let height = px(tile_height(low));
        let owner = cx.entity().downgrade();
        let shown = &TILES[..tiles_that_fit(width)];
        let tiles: Vec<_> =
            shown.iter().map(|tile| self.render_tile(*tile, low, height, radius, cx)).collect();
        div().size_full().flex().gap(px(GAP)).children(tiles).child(
            Button::new("more-captures")
                .flex_none()
                .w(px(MORE))
                .h(height)
                .rounded(radius)
                .border_color(gpui::transparent_black())
                .icon(ui_icon(cx, "history-more-actions", 18.))
                .accessibility_label(tr("More ways to capture"))
                .tooltip(tr("Delay, last region, exact pixels, GIF…"))
                .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, window, cx| {
                    capture_menu(menu, &owner, window, cx)
                }),
        )
    }

    fn render_tile(
        &self,
        (id, cmd, label): (&'static str, Cmd, &'static str),
        low: bool,
        height: gpui::Pixels,
        radius: gpui::Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let colors = cx.theme().colors;
        let main = cmd == Cmd::NewScreenshot;
        let keys = cmd.shortcut(self);
        let about = tr(match cmd {
            Cmd::NewScreenshot => {
                "Freeze the screen, pick an area or window, then annotate, copy or save"
            }
            _ => "Right-click for more options",
        });
        let tooltip = match &keys {
            Some(keys) => format!("{keys} · {about}").into(),
            None => about,
        };
        // Long combinations would cover the icon; the tooltip has every one.
        let badge = keys
            .map(|keys| keys.replace("PrintScreen", "Print"))
            .filter(|keys| !low && keys.len() <= if main { 12 } else { 6 });
        let icon = ui_icon(cx, cmd.icon(), if low { 16. } else { 19. })
            .when(main, |icon| icon.text_color(colors.primary_foreground));
        let owner = cx.entity().downgrade();
        let button = Button::new(id)
            .when(main, Button::primary)
            .w_full()
            .h(height)
            .rounded(radius)
            .border_color(gpui::transparent_black())
            .relative()
            .accessibility_label(tr(label))
            .tooltip(tooltip)
            .disabled(!cmd.enabled(self))
            .on_click(cx.listener(move |this, _, window, cx| cmd.run(this, window, cx)))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .map(|view| if low { view.gap_2() } else { view.flex_col().gap(px(5.)) })
                    .text_sm()
                    .when(main, |view| view.font_weight(gpui::FontWeight::SEMIBOLD))
                    .child(icon)
                    .child(div().max_w_full().text_ellipsis().child(tr(label))),
            )
            .children(badge.map(|keys| {
                div()
                    .absolute()
                    .top(px(5.))
                    .right(px(6.))
                    .text_size(px(11.))
                    .text_color(if main { colors.primary_foreground } else { colors.muted_foreground })
                    .child(keys)
            }));
        div()
            .id((id, 0usize))
            .flex_basis(px(0.))
            .flex_grow(if main { MAIN } else { 1. })
            .min_w_0()
            .child(button)
            .context_menu(move |menu, _, cx| tile_menu(menu, &owner, cmd, cx))
    }

    /// The switches for every capture. At least one result always stays on.
    fn render_after_capture(&self, cx: &mut Context<Self>) -> gpui::Div {
        let profile = self.output_profile;
        let blocked = self.work_blocked() || self.preview_active;
        let edits = profile == CaptureOutputProfile::AnnotateFirst;
        let (copy, save) = (profile.copies(), profile.saves());
        let choices = [
            (
                "after-capture-copy",
                "Copy",
                "Copy to clipboard",
                copy,
                CaptureOutputProfile::from_switches(!copy, save).filter(|_| !edits),
            ),
            (
                "after-capture-save",
                "Save",
                "Save to folder",
                save,
                CaptureOutputProfile::from_switches(copy, !save).filter(|_| !edits),
            ),
            (
                "after-capture-edit",
                "Edit first",
                "Open the editor first. You copy or save from there.",
                edits,
                Some(match edits {
                    true => CaptureOutputProfile::SaveAndCopy,
                    false => CaptureOutputProfile::AnnotateFirst,
                }),
            ),
        ];
        let uploads = self.preferences.upload_after_capture;
        let destination = self.upload_destination.is_some();
        let upload_note = match (uploads, destination) {
            (_, false) => tr("Set up a destination first"),
            (true, _) => tr("Every new capture is uploaded"),
            (false, _) => tr("Nothing uploads on its own"),
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(GAP))
            .child(hint(cx, "After capture").pr_1())
            .children(choices.map(|(id, label, note, on, next)| {
                chip(cx, id, label, on)
                    .tooltip(tr(note))
                    .disabled(blocked || next.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(next) = next {
                            this.choose_output_profile(next, cx);
                        }
                    }))
            }))
            .child(
                chip(cx, "after-capture-upload", "Upload", uploads)
                    .tooltip(upload_note)
                    .disabled(self.settings_loading || self.settings_saving || self.quitting)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // Switching it off must work without a destination too.
                        if uploads || destination {
                            this.change_preferences(
                                |preferences| preferences.upload_after_capture = !uploads,
                                cx,
                            );
                        } else {
                            this.add_destination(cx);
                        }
                    })),
            )
            .child(
                Button::new("after-capture-more")
                    .ghost()
                    .small()
                    .icon(ui_icon(cx, "nav-settings", 14.))
                    .accessibility_label(tr("More capture settings"))
                    .tooltip(tr("More capture settings"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings(SettingsSection::Capture, cx)
                    })),
            )
    }
}

/// A small switch with a check mark while it is on.
fn chip(cx: &App, id: &'static str, label: &'static str, on: bool) -> Button {
    let theme = cx.theme();
    let button = Button::new(id)
        .outline()
        .small()
        .rounded(theme.radius_full())
        .px(px(10.))
        .label(tr(label))
        .toggled(on);
    match on {
        true => button.icon(ui_icon(cx, "select-history-entry", 13.)).bg(theme.colors.accent),
        false => button,
    }
}

#[cfg(test)]
#[test]
fn a_narrow_window_keeps_the_main_ways_to_capture() {
    assert_eq!(tiles_that_fit(100.), 2);
    assert!(tiles_that_fit(460.) >= 3);
    assert_eq!(tiles_that_fit(840.), TILES.len());
}
