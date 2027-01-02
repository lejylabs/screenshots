//! Workspace presentation; jobs, persistence and pixels belong to the controller.
mod after_capture;
mod qr_code;
pub(crate) use after_capture::ProgramFields;
mod capture_bar;
mod cloud;
mod color_picker;
pub(crate) use part::Parts;
pub(crate) use cloud::Cloud;
pub(crate) use color_picker::{ColorPicked, ColorPicker};
mod commands;
mod confirm;
#[cfg(target_os = "windows")]
mod cut;
#[cfg(target_os = "windows")]
pub(crate) use cut::Cutting;
mod flyout;
mod image_change;
pub(crate) use image_change::ImageChange;
mod library;
mod library_rows;
pub(super) use library::{LibraryGrid, MAX_HISTORY_ENTRIES};
pub(crate) use library::file_size;
#[cfg(target_os = "windows")]
pub(crate) use library::clock;
mod nav;
mod part;
mod settings;
mod shortcuts;
#[cfg(target_os = "windows")]
mod shortcut_file;
mod storage_form;
pub(crate) use storage_form::StorageForm;
#[cfg(all(test, target_os = "windows"))]
pub(crate) use storage_form::StorageKind;
mod sources;
mod style;
pub(crate) use style::StyleSource;
mod themes;
mod updates;
mod uploads;

pub(super) use commands::PaletteMode;
pub(super) use flyout::Flyouts;
pub(super) use settings::SettingsSection;
pub(super) use shortcuts::ShortcutFields;
pub(super) use updates::Updates;

use super::*;
use commands::{Cmd, commands};
use crate::ui::{
    ActiveTheme as _, Button, Disableable as _, DropdownMenu as _, Icon, Input, Popover,
    PopupMenuItem, RadioGroup, ScrollableElement as _, Selectable as _, Sizable as _, StatusBar,
    Switch, TitleBar,
};
use gpui_base::TestSupportExt as _;

const NAV_WIDTH: f32 = 196.;

/// State every page needs to enable its controls.
#[derive(Clone, Copy)]
struct Page {
    busy: bool,
    unavailable: bool,
    width: f32,
}

fn panel(cx: &App) -> gpui::Div {
    let theme = theme::current(cx);
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .p_4()
        .gap_3()
        .when(theme.workbench, |panel| panel.p_3().gap_2())
        .flex()
        .flex_col()
        .rounded(px(theme.panel_radius))
        .border_1()
        .border_color(colors.border)
        .bg(colors.group_box)
}

fn section_title(title: &'static str) -> gpui::Div {
    div().font_weight(gpui::FontWeight::SEMIBOLD).child(tr(title))
}

pub(crate) fn hint(cx: &App, text: impl Into<gpui::SharedString>) -> gpui::Div {
    plain_hint(cx, tr(text))
}

/// Names and addresses, which are the same in every language.
fn plain_hint(cx: &App, text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

/// Shows the message that changed last, so results never hide behind older ones.
#[derive(Default)]
pub(super) struct StatusLine {
    seen: [String; 8],
    latest: String,
}

impl StatusLine {
    fn update(&mut self, current: [&str; 8]) {
        let first = self.seen.iter().all(String::is_empty);
        for (seen, now) in self.seen.iter_mut().zip(current) {
            if seen.as_str() != now {
                now.clone_into(seen);
                if !first && !now.is_empty() {
                    now.clone_into(&mut self.latest);
                }
            }
        }
        if self.latest.is_empty() {
            current[0].clone_into(&mut self.latest);
        }
    }
}

/// The settings list every shortcut; the status line only names those that do not work.
fn shortcut_problems(status: &str) -> String {
    status
        .split(" | ")
        .filter(|part| {
            ["unavailable", "Could not", "failed"]
                .iter()
                .any(|word| part.contains(word))
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

fn age(created_at: &str) -> String {
    shared::timestamp::age_of(created_at).unwrap_or_else(|| created_at.to_owned())
}

/// Compact replacement for long option lists: shows the choice, opens the rest on demand.
/// Output choices of one task; the first follows the general setting.
const OUTPUT_CHOICES: [&str; 5] = [
    "Default",
    "Copy only",
    "Save only",
    "Save and copy",
    "Annotate first",
];

fn output_choice(profile: Option<CaptureOutputProfile>) -> usize {
    profile
        .and_then(|profile| {
            CaptureOutputProfile::ALL
                .iter()
                .position(|item| *item == profile)
        })
        .map_or(0, |index| index + 1)
}

fn choice_menu<T: 'static>(
    cx: &mut Context<T>,
    id: (&'static str, usize),
    name: String,
    labels: Vec<gpui::SharedString>,
    selected: usize,
    disabled: bool,
    pick: impl Fn(&mut T, usize, &mut Context<T>) + 'static,
) -> gpui::AnyElement {
    let labels: Vec<_> = labels.into_iter().map(tr).collect();
    let owner = cx.entity().downgrade();
    let pick = std::rc::Rc::new(pick);
    let current = labels.get(selected).cloned().unwrap_or_default();
    Button::new(id)
        .outline()
        .small()
        .accessibility_label(tr(format!("{name}: {current}")))
        .label(current)
        .dropdown_caret(true)
        .disabled(disabled)
        .dropdown_menu(move |menu, _, _| {
            labels
                .iter()
                .cloned()
                .enumerate()
                .fold(menu, |menu, (index, label)| {
                    let (owner, pick) = (owner.clone(), pick.clone());
                    menu.item(
                        PopupMenuItem::new(label)
                            .checked(index == selected)
                            .on_click(move |_, _, cx| {
                                owner.update(cx, |this, cx| pick(this, index, cx)).ok();
                            }),
                    )
                })
        })
        .into_any_element()
}

pub(super) fn valid_search(value: &str) -> bool {
    value.len() <= 512 && !value.chars().any(char::is_control)
}

pub(super) fn exact_region_request(
    display: &DisplayInfo,
    values: &[String; 4],
) -> Result<app_core::RememberedRegion, String> {
    let mut numbers = [0; 4];
    for (value, number) in values.iter().zip(&mut numbers) {
        if value.is_empty() || value.len() > 10 || !value.bytes().all(|byte| byte.is_ascii_digit())
        {
            return Err("Enter X, Y, width and height as whole physical pixel values.".into());
        }
        *number = value
            .parse::<u32>()
            .map_err(|_| "A pixel value is too large.".to_string())?;
    }
    let area = app_core::PixelRegion {
        x: numbers[0],
        y: numbers[1],
        width: numbers[2],
        height: numbers[3],
    };
    app_core::RememberedRegion::from_display(display, area)
        .map_err(|error| match error {
            app_core::CaptureError::MemoryLimit => "The display or region exceeds the 256 MiB image limit.".into(),
            app_core::CaptureError::StaleRegion | app_core::CaptureError::EmptyFrame => "Display geometry is unavailable. Refresh displays.".into(),
            _ => "The region must have a positive size and fit inside this display. Refresh displays if their geometry changed.".into(),
        })
}

fn page_padding(window: &Window, cx: &App) -> f32 {
    let theme = theme::current(cx);
    let dense = theme.classic || theme.workbench;
    if dense || window.viewport_size().width < px(820.) { 16. } else { 24. }
}

impl Render for CaptureWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.updates_on_screen(window, cx);
        if self.page == ControlPage::Settings && self.upload_form_open {
            if self.upload_form_inputs.is_none() {
                self.upload_form_inputs = Some(std::array::from_fn(|index| {
                    cx.new(|cx| {
                        crate::ui::InputState::new(window, cx)
                            .default_value(["", "file", "/url"][index])
                            .placeholder(["https://host.example/upload", "file", "/url"][index])
                            .validate(move |value, _| {
                                value.len() <= [2048, 64, 256][index]
                                    && !value.chars().any(char::is_control)
                            })
                    })
                }));
            }
        } else {
            self.upload_form_inputs = None;
        }
        if self.page == ControlPage::Settings && self.upload_credential_open {
            if self.upload_credential_inputs.is_none() {
                let reference = self
                    .upload_destination
                    .as_ref()
                    .and_then(|destination| destination.credential_reference())
                    .unwrap_or("main")
                    .to_string();
                self.upload_credential_inputs = Some([
                    cx.new(|cx| {
                        crate::ui::InputState::new(window, cx)
                            .default_value(reference.clone())
                            .placeholder("main")
                            .validate(|value, _| {
                                value.len() <= 64 && !value.chars().any(char::is_control)
                            })
                    }),
                    cx.new(|cx| {
                        crate::ui::InputState::new(window, cx)
                            .placeholder(tr("username"))
                            .validate(|value, _| {
                                value.len() <= 256 && !value.chars().any(char::is_control)
                            })
                    }),
                    cx.new(|cx| {
                        crate::ui::InputState::new(window, cx)
                            .masked(true)
                            .placeholder(tr("token or password"))
                            .validate(|value, _| {
                                value.len() <= 2560 && !value.chars().any(char::is_control)
                            })
                    }),
                ]);
            }
        } else {
            self.upload_credential_inputs = None;
        }
        if self.page == ControlPage::Settings && self.upload_named_open {
            if self.upload_named_input.is_none() {
                self.upload_named_input = Some(cx.new(|cx| {
                    crate::ui::InputState::new(window, cx)
                        .placeholder(tr("Host"))
                        .validate(|value, _| {
                            value.len() <= 64 && !value.chars().any(char::is_control)
                        })
                }));
            }
        } else {
            self.upload_named_input = None;
        }
        if self.page == ControlPage::Settings {
            if !self.settings_loading && self.capture_delay_input.is_none() {
                self.capture_delay_input = Some(self.number_field(self.capture_delay_seconds, 2, window, cx));
            }
        } else {
            self.capture_delay_input = None;
        }
        if self.page == ControlPage::History
            && (self.last_capture.is_some() || self.last_saved.is_some())
        {
            if let app_core::ExportSize::Width(value)
            | app_core::ExportSize::Height(value)
            | app_core::ExportSize::Exact(value, _) = self.export_size
            {
                if self.export_dimension_input.is_none() {
                    self.export_dimension_input = Some(cx.new(|cx| {
                        crate::ui::InputState::new(window, cx)
                            .default_value(value.to_string())
                            .validate(|value, _| {
                                value.len() <= 10 && value.bytes().all(|byte| byte.is_ascii_digit())
                            })
                    }));
                }
            } else {
                self.export_dimension_input = None;
            }
        } else {
            self.export_dimension_input = None;
        }
        if self.export_dimension_input.is_some()
            && let app_core::ExportSize::Exact(_, height) = self.export_size
        {
            if self.export_height_input.is_none() {
                self.export_height_input = Some(cx.new(|cx| {
                    crate::ui::InputState::new(window, cx)
                        .default_value(height.to_string())
                        .validate(|value, _| {
                            value.len() <= 10 && value.bytes().all(|byte| byte.is_ascii_digit())
                        })
                }));
            }
        } else {
            self.export_height_input = None;
        }
        if self.page == ControlPage::Settings
            && !self.settings_loading
            && self.jpeg_quality_input.is_none()
        {
            self.jpeg_quality_input = Some(self.number_field(self.jpeg_quality, 3, window, cx));
        }
        if self.page != ControlPage::Settings {
            self.jpeg_quality_input = None;
        }
        if self.page == ControlPage::Settings
            && !self.settings_loading
            && self.filename_template_input.is_none()
        {
            let mut field = |value: &str, empty: &'static str| {
                let value = value.to_owned();
                let input = cx.new(|cx| {
                    crate::ui::InputState::new(window, cx)
                        .default_value(value)
                        .placeholder(tr(empty))
                        .validate(|value, _| {
                            value.len() <= app_core::MAX_NAME_TEMPLATE
                                && !value.chars().any(char::is_control)
                        })
                });
                // The example below the fields follows what is typed.
                cx.subscribe(&input, |_, _, event: &crate::ui::InputEvent, cx| {
                    if matches!(event, crate::ui::InputEvent::Change) {
                        cx.notify();
                    }
                })
                .detach();
                Some(input)
            };
            self.filename_template_input = field(&self.filename_template, "Default names");
            self.window_name_input =
                field(&self.preferences.window_name_template, "Same as above");
            self.folder_template_input = field(&self.preferences.folder_template, "No subfolder");
        }
        if self.page == ControlPage::Settings
            && !self.settings_loading
            && self.proxy_input.is_none()
        {
            let address = match app_core::NetworkProxy::parse(&self.preferences.proxy) {
                Ok(app_core::NetworkProxy::Address(address)) => address,
                _ => String::new(),
            };
            self.link_format_input = Some(cx.new(|cx| {
                crate::ui::InputState::new(window, cx)
                    .default_value(self.preferences.own_link_format.clone())
                    .placeholder("{name}: {url}")
                    .validate(|value, _| {
                        value.len() <= app_core::LinkFormat::MAX_OWN
                            && !value.chars().any(char::is_control)
                    })
            }));
            self.proxy_input = Some(cx.new(|cx| {
                crate::ui::InputState::new(window, cx)
                    .default_value(address)
                    .placeholder("proxy.example:8080")
                    .validate(|value, _| value.len() <= 256 && !value.chars().any(char::is_control))
            }));
        }
        self.prepare_program_fields(window, cx);
        if self.page != ControlPage::Settings {
            self.drop_name_inputs();
            self.proxy_input = None;
            // Something may be connected until the next visit.
            #[cfg(target_os = "windows")]
            {
                self.recording_devices = crate::screen_jobs::Devices::Unknown;
            }
            self.link_format_input = None;
        }
        self.close_tags_input();
        if self.page == ControlPage::Sources
            && self.capture_capabilities().capture_region
            && self.exact_region_inputs.is_none()
        {
            self.exact_region_inputs = Some(std::array::from_fn(|index| {
                cx.new(|cx| {
                    crate::ui::InputState::new(window, cx)
                        .default_value(["0", "0", "400", "300"][index])
                        .validate(|value, _| {
                            value.len() <= 10 && value.bytes().all(|byte| byte.is_ascii_digit())
                        })
                })
            }));
            self.region_preset_name = Some(cx.new(|cx| {
                crate::ui::InputState::new(window, cx)
                    .placeholder(tr("Preset name"))
                    .validate(|value, _| value.len() <= 64 && !value.chars().any(char::is_control))
            }));
        }
        if self.page != ControlPage::Sources {
            self.exact_region_inputs = None;
            self.region_preset_name = None;
        }

        let window_id = window.window_handle().window_id();
        if self.focus_guard.as_ref().map(|(id, _)| *id) != Some(window_id) {
            let guard = cx.on_focus_lost(window, |this, window, cx| {
                window.focus(&this.focus_handle, cx);
            });
            self.focus_guard = Some((window_id, guard));
        }
        let colors = cx.theme().colors;
        let busy = self.busy();
        let unavailable = self.work_blocked();
        let shortcut_problems = shortcut_problems(&self.hotkey_status);
        self.status.update([
            &self.capture_status,
            &self.settings_status,
            &self.history_preview_status,
            &self.upload_status,
            &shortcut_problems,
            &self.history_action_status,
            &self.clipboard_status,
            &self.save_status,
        ]);
        let padding = page_padding(window, cx);
        if self.parts.is_none() {
            self.parts = Some(part::Parts::new(cx));
        }
        let page = Page {
            busy,
            unavailable,
            width: f32::from(window.viewport_size().width) - NAV_WIDTH - padding * 2.,
        };
        // A low window needs the room for the images. Another size is drawn anew anyway: the
        // bounds of the tiles change with it.
        self.tile_room = (page.width, window.viewport_size().height < px(620.));
        if self.page == ControlPage::History {
            self.prepare_library_grid(page.width, cx);
        }
        let drop_owner = cx.entity().downgrade();
        div()
            .id("capture-home")
            .font_family(crate::theme::font(cx))
            .track_focus(&self.focus_handle)
            .on_hover(cx.listener(|this, over: &bool, _, cx| this.flyout_over_window(*over, cx)))
            .hover_listener_mode(gpui::HoverListenerMode::InputModalityIndependent)
            .key_context("CaptureWorkspace")
            .flex()
            .flex_col()
            .size_full()
            .bg(colors.background)
            .text_color(colors.foreground)
            .can_drop(move |value, _, cx| (value.is::<gpui::ExternalPaths>()||value.is::<gpui::ExternalImageDrop>()||value.is::<gpui::ExternalUrlDrop>())
                && drop_owner.upgrade().is_some_and(|owner| {
                    let busy = owner.read(cx).image_input_busy();
                    #[cfg(all(target_os = "windows", screenshots_native_drop_acceptance))]
                    if busy { gpui_platform_windows::native_drop_acceptance_busy_admission(); }
                    !busy
                }))
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                this.open_dropped_image(paths.paths(), cx);
            }))
            .on_drop(cx.listener(|this,data:&gpui::ExternalImageDrop,_,cx|this.open_dropped_encoded(data,cx)))
            .on_drop(cx.listener(|this,data:&gpui::ExternalUrlDrop,_,cx|this.open_dropped_url(data,cx)))
            .on_action(cx.listener(|this, _: &OpenProbeOverlays, _, cx| {
                this.open_overlays(OverlayMode::Probe, cx)
            }))
            .on_action(cx.listener(|this, _: &OpenFullscreenOverlays, _, cx| {
                this.open_overlays(OverlayMode::Fullscreen, cx)
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| this.cancel_overlays(cx)))
            .on_action(cx.listener(|this, _: &CapturePrimary, _, cx| this.capture_primary(cx)))
            .on_action(cx.listener(|this, _: &CaptureAll, _, cx| this.capture_all(cx)))
            .on_action(
                cx.listener(|this, _: &CaptureCenterRegion, _, cx| this.capture_center_region(cx)),
            )
            .on_action(cx.listener(|this, _: &NewScreenshot, _, cx| this.select_region_to_edit(cx)))
            .on_action(cx.listener(|this, _: &OpenImage, _, cx| this.open_image(cx)))
            .on_action(cx.listener(|this, _: &PasteImage, _, cx| this.paste_image(cx)))
            .on_action(cx.listener(|this, _: &ShowLibrary, window, cx| { window.focus(&this.focus_handle, cx); this.show_page(ControlPage::History, cx); }))
            .on_action(cx.listener(|this, _: &ShowUploads, window, cx| { window.focus(&this.focus_handle, cx); this.show_page(ControlPage::Uploads, cx); }))
            .on_action(cx.listener(|this, _: &ShowCommands, window, cx| this.open_palette(PaletteMode::Commands, window, cx)))
            .on_action(cx.listener(|this, _: &ShowSources, window, cx| { window.focus(&this.focus_handle, cx); this.show_page(ControlPage::Sources, cx); }))
            .on_action(cx.listener(|this, _: &ShowSettings, window, cx| { window.focus(&this.focus_handle, cx); this.show_page(ControlPage::Settings, cx); }))
            .on_action(|_: &Quit, _, cx| cx.defer(close_application))
            .child(self.render_window_titlebar(cx))
            .child(match self.page {
                // The settings have their own navigation and fill the window.
                ControlPage::Settings => self.render_settings(page_padding(window, cx), cx).into_any_element(),
                _ => div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .children(self.parts.as_ref().map(|parts| {
                        let size = gpui::StyleRefinement::default()
                            .flex_none()
                            .w(px(NAV_WIDTH))
                            .h_full();
                        part::show(&parts.nav, size, window)
                    }))
                    .children(self.parts.as_ref().map(|parts| {
                        let size =
                            gpui::StyleRefinement::default().flex_1().min_w_0().min_h_0().h_full();
                        part::show(&parts.page, size, window)
                    }))
                    .into_any_element(),
            })
            .child(self.render_status(cx))
    }
}

impl CaptureWorkspace {
    /// Everything beside the left column; the settings have a frame of their own.
    fn render_page(&self, window: &Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = theme::current(cx);
        let dense = theme.classic || theme.workbench;
        let padding = page_padding(window, cx);
        let page =
            Page { busy: self.busy(), unavailable: self.work_blocked(), width: self.tile_room.0 };
        // The library scrolls its own list.
        let fixed = self.page == ControlPage::History;
        let shown = match self.page {
            ControlPage::Uploads => Some(self.render_uploads(cx)),
            ControlPage::Sources => Some(self.render_sources(page, cx)),
            ControlPage::History => Some(self.render_library(page, cx)),
            ControlPage::Settings => None,
        };
        let content = shown.map(|shown| {
            let content = div()
                .flex()
                .flex_col()
                .gap_4()
                .when(dense, |content| content.gap_3())
                .p(px(padding))
                .when(fixed, |content| content.size_full().pb_0())
                .child(self.render_capture_bar(page, window, cx))
                .children(self.render_running_work(cx))
                .child(shown);
            let area = div()
                .id("control-content")
                .flex_1()
                .min_w_0()
                .min_h_0()
                .h_full();
            if fixed {
                area.child(content).into_any_element()
            } else {
                area.overflow_y_scrollbar().child(content).into_any_element()
            }
        });
        content.unwrap_or_else(|| gpui::Empty.into_any_element())
    }

    fn busy(&self) -> bool {
        self.copying || self.saving || self.busy_apart_from_outputs()
    }

    fn busy_apart_from_outputs(&self) -> bool {
        self.capturing
            || self.editor.is_some()
            || self.editor_closing
            || self.capture_delay.is_some()
            || self.quitting
            || self.settings_loading
            || self.settings_saving
            || self.switching_graphics
            || self.history_mutating
    }

    /// The next capture does not wait for the last one to be saved.
    fn captures_blocked(&self) -> bool {
        self.busy_apart_from_outputs()
            || self.output_blocks_capture()
            || self.output_directory.is_none()
    }

    /// No new edit can start right now.
    fn work_blocked(&self) -> bool {
        self.busy() || self.output_directory.is_none()
    }

    /// A number that is saved with Enter or when the field is left.
    fn number_field(
        &self,
        value: u8,
        digits: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Entity<crate::ui::InputState> {
        use crate::ui::InputEvent;
        let input = cx.new(|cx| {
            crate::ui::InputState::new(window, cx)
                .default_value(value.to_string())
                .validate(move |value, _| {
                    value.len() <= digits && value.bytes().all(|byte| byte.is_ascii_digit())
                })
        });
        cx.subscribe(&input, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                this.save_typed_numbers(cx);
            }
        })
        .detach();
        input
    }

    /// Way back from a secondary page.
    fn back_to_images(&self, cx: &mut Context<Self>) -> Button {
        Button::new("back-to-images")
            .ghost()
            .small()
            .icon(ui_icon(cx, "back", 16.))
            .label(tr("Images"))
            .on_click(cx.listener(|this, _, _, cx| this.show_page(ControlPage::History, cx)))
    }

    /// Work that can be stopped stays visible on every page.
    fn render_running_work(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let radius = theme::current(cx).radius;
        let background = cx.theme().button;
        let banner = move || {
            div()
                .px_3()
                .py_2()
                .rounded(px(radius))
                .bg(background)
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .text_sm()
        };
        let mut banners = Vec::new();
        if self.capture_delay.is_some() {
            banners.push(
                banner()
                    .child(div().flex_1().child(tr(self.capture_status.clone())))
                    .child(ui_button(
                        cx,
                        "cancel-delayed-capture",
                        "Cancel",
                        false,
                        false,
                        cx.listener(|this, _, _, cx| this.cancel_capture_delay(cx)),
                    )),
            );
        }
        if let Some(flag) = &self.history_export_cancel {
            banners.push(
                banner()
                    .child(div().flex_1().child(tr(self.save_status.clone())))
                    .child(ui_button(
                        cx,
                        "cancel-history-export",
                        "Cancel",
                        flag.load(std::sync::atomic::Ordering::Relaxed),
                        false,
                        cx.listener(|this, _, _, cx| this.cancel_history_export(cx)),
                    )),
            );
        }
        #[cfg(target_os = "windows")]
        if let Some((percent, ending)) = self.cut_progress() {
            banners.push(
                banner()
                    .child(div().flex_1().child(tr(format!("Saving the recording… {percent:.0} %"))))
                    .child(ui_button(
                        cx,
                        "cancel-cut",
                        "Cancel",
                        ending,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.cancel_cut();
                            cx.notify();
                        }),
                    )),
            );
        }
        if self.upload_cancel.is_some() || self.upload_url.is_some() {
            banners.push(self.render_upload_result(banner(), cx));
        }
        (!banners.is_empty()).then(|| div().flex().flex_col().gap_2().children(banners))
    }

    fn render_window_titlebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const SEARCH: f32 = 270.;
        let colors = cx.theme().colors;
        let workbench = crate::theme::current(cx).workbench;
        TitleBar::new()
            .when(workbench, |bar| bar.h(px(crate::ui::tokens::WORKBENCH_BAR)).bg(colors.title_bar))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(Icon::new(crate::ui::IconName::Shotlet).small().text_color(gpui::rgb(0xf0603a)))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Shotlet"),
                    )
                    .child(
                        div()
                            .id("workspace-heading")
                            .role(gpui::Role::Heading)
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(colors.muted_foreground)
                            .text_ellipsis()
                            .aria_label(tr(page_title(self.page)))
                            .child(tr(page_title(self.page))),
                    )
            )
            // Keeps the title and the button beside it away from the search.
            .child(div().flex_none().w(px(SEARCH)))
            .middle(
                Button::new("search-commands")
                    .small()
                    .w(px(SEARCH))
                    .border_color(gpui::transparent_black())
                    .accessibility_label(tr("Search commands"))
                    .tooltip(tr("Find any command by name"))
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_color(colors.muted_foreground)
                            .child(ui_icon(cx, "search-commands", 14.))
                            .child(div().flex_1().child(tr("Search commands")))
                            .child(key_hint("k", cx)),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_palette(PaletteMode::Commands, window, cx)
                    })),
            )
            .child(
                div().flex_1().flex().justify_end().child(
                    div().flex_none().occlude().child(
                        Button::new("report-bug")
                            .ghost()
                            .small()
                            .icon(ui_icon(cx, "report-bug", 14.))
                            .accessibility_label(tr("Report a bug"))
                            .tooltip(tr("Report a bug on GitHub"))
                            .on_click(|_, _, cx| cx.open_url(&app_core::issues_page())),
                    ),
                ),
            )
    }

    fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let folder = self
            .output_directory
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| language::tr_text("Loading save folder…"));
        let message = tr(self.status.latest.clone());
        let working = self.busy() || self.tool_busy || self.upload_cancel.is_some();
        let version = gpui::SharedString::from(format!("v{}", app_core::version()));
        let updates = self.render_update_hints(cx);
        div().id("status-bar").test_support().flex_none().child(
            StatusBar::new()
                .h(px(26.))
                .left(
                    div()
                        .id("app-version")
                        .test_support()
                        .flex_none()
                        .aria_label(version.clone())
                        .child(version),
                )
                .when(!updates.is_empty(), |bar| {
                    bar.left(div().flex().flex_none().items_center().gap_1().children(updates))
                })
                .when(working, |bar| {
                    bar.right(ui_icon(cx, "working", 12.).text_color(cx.theme().foreground))
                })
                .right(
                    div()
                        .id("status-message")
                        .test_support()
                        .min_w_0()
                        .text_ellipsis()
                        .aria_label(message.clone())
                        .child(message),
                )
                .right(div().flex_none().w(px(1.)).h(px(12.)).bg(cx.theme().border))
                .right(
                    div()
                        .id("status-folder")
                        .test_support()
                        .flex_none()
                        .max_w(px(320.))
                        .text_ellipsis()
                        .aria_label(folder.clone())
                        .child(folder),
                ),
        )
    }

}

fn key_hint(key: &str, cx: &App) -> crate::ui::Kbd {
    let key = format!(
        "{}-{key}",
        if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        }
    );
    crate::ui::Kbd::new(
        gpui::Keystroke::parse_with_os(&key, cx.platform_info().os)
            .expect("fixed application shortcut"),
    )
}

fn page_title(page: ControlPage) -> &'static str {
    match page {
        ControlPage::History => "Images",
        ControlPage::Sources => "Exact region",
        ControlPage::Uploads => "Upload history",
        ControlPage::Settings => "Settings",
    }
}

pub(super) fn ui_icon(cx: &App, id: &'static str, edge: f32) -> Icon {
    use crate::ui::IconName as Glyph;
    let glyph = match id {
        "select-region" | "repeat-region" | "workspace-annotate" => Glyph::Crop,
        "select-region-to-edit" | "capture-options" => Glyph::Camera,
        "delayed-region" => Glyph::Timer,
        "nav-captures" | "preview-history-file" => Glyph::Image,
        "nav-library" => Glyph::Library,
        "nav-sources" | "capture-primary" | "capture-all" => Glyph::Monitor,
        "nav-uploads" => Glyph::Upload,
        "nav-tools" => Glyph::Wrench,
        "nav-after" => Glyph::ListChecks,
        "nav-destination" => Glyph::Server,
        "pick-window" => Glyph::AppWindow,
        "screen-text" => Glyph::ScanText,
        "screen-qr" => Glyph::QrCode,
        "screen-color" => Glyph::Pipette,
        "screen-measure" => Glyph::Ruler,
        "pin-region" => Glyph::Pin,
        "scroll-capture" => Glyph::ArrowDown,
        "record-screen" => Glyph::Video,
        "paste-image" => Glyph::ClipboardPaste,
        "add-images" => Glyph::ImagePlus,
        "add-destination" => Glyph::Plus,
        "upload-history" => Glyph::Clock,
        "search-commands" => Glyph::Search,
        "report-bug" => Glyph::Bug,
        "back" => Glyph::ArrowLeft,
        "open-submenu" => Glyph::ChevronRight,
        "working" => Glyph::LoaderCircle,
        "settings-files" => Glyph::Folder,
        "settings-shortcuts" => Glyph::Keyboard,
        "nav-settings" => Glyph::Settings,
        "sidebar-folder" => Glyph::FolderOpen,
        "sidebar-quit" => Glyph::LogOut,
        "copy-history-file" | "card-copy" => Glyph::Copy,
        "edit-history-file" => Glyph::Pencil,
        "history-more-actions" => Glyph::Ellipsis,
        "select-history-entry" => Glyph::Check,
        "unselected-history-entry" => Glyph::Square,
        "appearance-shortcut" => Glyph::Palette,
        "tool-select" => Glyph::MousePointer,
        "tool-crop" => Glyph::Crop,
        "tool-cut" => Glyph::FoldVertical,
        "tool-frame" => Glyph::Square,
        "tool-ellipse" => Glyph::Circle,
        "tool-line" => Glyph::Minus,
        "tool-arrow" => Glyph::ArrowUpRight,
        "tool-pen" => Glyph::Pencil,
        "tool-text" => Glyph::Type,
        "tool-balloon" => Glyph::MessageSquare,
        "tool-number" => Glyph::ListOrdered,
        "tool-highlight" => Glyph::Highlighter,
        "tool-spotlight" => Glyph::Focus,
        "tool-lens" => Glyph::Search,
        "tool-copy" => Glyph::Stamp,
        "tool-picture" => Glyph::ImagePlus,
        "tool-sticker" => Glyph::Smile,
        "tool-redact" => Glyph::Shield,
        "tool-pixelate" => Glyph::Grid2x2,
        "tool-blur" => Glyph::Droplet,
        "tool-eraser" => Glyph::Eraser,
        "check-updates" => Glyph::RefreshCw,
        _ => Glyph::Image,
    };
    Icon::new(glyph)
        .size(gpui::rems(edge / 16.))
        .text_color(theme::icon_color(cx, id))
}

fn quiet_button(
    cx: &App,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    selected: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .label(tr(label))
        .disabled(disabled)
        .selected(selected)
        .toggled(selected)
        .when(selected, |button| {
            button.bg(rgba(theme::current(cx).capture << 8 | 0x40))
        })
        .when(
            matches!(
                id,
                "preview-history-file"
                    | "copy-history-file"
                    | "edit-history-file"
                    | "history-more-actions"
                    | "select-history-entry"
                    | "appearance-shortcut"
            ),
            |button| {
                button.icon(ui_icon(
                    cx,
                    if id == "select-history-entry" && !selected {
                        "unselected-history-entry"
                    } else {
                        id
                    },
                    16.,
                ))
            },
        )
        .on_click(on_click)
}

pub(super) fn capture_button(
    cx: &App,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    quiet_button(cx, id, label, disabled, false, on_click)
}

pub(super) fn ui_button(
    _: &App,
    id: &'static str,
    label: &'static str,
    disabled: bool,
    accented: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static,
) -> Button {
    Button::new(id)
        .small()
        .label(tr(label))
        .disabled(disabled)
        .when(accented, |button| button.primary())
        .on_click(on_click)
}
