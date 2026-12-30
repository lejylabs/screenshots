//! Choosing an appearance, and making, importing and exporting color themes.
use super::{
    color_picker::{ColorPicked, ColorPicker},
    settings::row,
    *,
};
use crate::ui::{InputEvent, InputState, WindowExt as _};
use app_core::{CustomTheme, ThemeColors, UiTheme, format_color, parse_color};

/// The choice of an appearance: general looks, dark and light themes, themes of the user.
fn theme_menu(
    cx: &mut Context<CaptureWorkspace>,
    own: &[CustomTheme],
    disabled: bool,
) -> impl IntoElement {
    let selected = theme::selected(cx);
    let mut groups = [const { Vec::new() }; 4];
    for choice in UiTheme::BUILT_IN {
        let group = match choice {
            UiTheme::Classic | UiTheme::Shotlet | UiTheme::Dark | UiTheme::Oldschool => 0,
            _ if crate::ui::tokens::palette(*choice, &[]).is_dark() => 1,
            _ => 2,
        };
        groups[group].push((*choice, built_in_name(*choice)));
    }
    groups[3] = own
        .iter()
        .map(|theme| (UiTheme::Custom(theme.id), theme.name.clone().into()))
        .collect();
    let current = groups
        .iter()
        .flatten()
        .find(|(choice, _)| *choice == selected)
        .map_or_else(|| built_in_name(UiTheme::default()), |(_, name)| name.clone());
    let owner = cx.entity().downgrade();
    Button::new("appearance")
        .outline()
        .small()
        .accessibility_label(format!("{}: {current}", tr("Theme")))
        .label(current)
        .dropdown_caret(true)
        .disabled(disabled)
        .dropdown_menu(move |menu, _, _| {
            groups.iter().filter(|group| !group.is_empty()).fold(menu, |menu, group| {
                group.iter().fold(menu.separator(), |menu, (choice, name)| {
                    let (owner, choice) = (owner.clone(), *choice);
                    menu.item(
                        PopupMenuItem::new(name.clone())
                            .checked(choice == selected)
                            .on_click(move |_, _, cx| {
                                owner.update(cx, |this, cx| this.choose_theme(choice, cx)).ok();
                            }),
                    )
                })
            })
        })
}

fn built_in_name(theme: UiTheme) -> gpui::SharedString {
    match theme {
        UiTheme::Classic => tr("Classic (default)"),
        UiTheme::Dark => tr("Dark"),
        // The others are names.
        _ => theme.label().unwrap_or_default().into(),
    }
}

struct ThemeDialog {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    /// The theme being changed; a new one has no number yet.
    id: Option<u32>,
    name: gpui::Entity<InputState>,
    colors: Vec<gpui::Entity<InputState>>,
    /// The color the picker below the fields changes.
    active: usize,
    picker: gpui::Entity<ColorPicker>,
    delete_asked: bool,
    error: Option<String>,
}

impl ThemeDialog {
    fn new(
        owner: gpui::WeakEntity<CaptureWorkspace>,
        id: Option<u32>,
        name: String,
        colors: ThemeColors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // However the dialog goes away, colors that were not saved go with it.
        cx.on_release(|_, cx| theme::end_preview(cx)).detach();
        let name = cx.new(|cx| {
            InputState::new(window, cx).default_value(name).validate(|value, _| {
                value.chars().count() <= CustomTheme::NAME_CHARS
                    && !value.chars().any(char::is_control)
            })
        });
        cx.subscribe(&name, |this, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                this.error = None;
                cx.notify();
            }
        })
        .detach();
        let picker = cx.new(|cx| {
            ColorPicker::new(colors.values()[0], tr(ThemeColors::LABELS[0]), cx)
        });
        cx.subscribe_in(&picker, window, |this, _, ColorPicked { color, .. }, window, cx| {
            let color = format_color(*color);
            this.colors[this.active].update(cx, |input, cx| input.set_value(color, window, cx));
            this.changed(cx);
        })
        .detach();
        let colors = colors
            .values()
            .into_iter()
            .enumerate()
            .map(|(index, color)| {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(format_color(color))
                        .validate(|value, _| value.len() <= 16)
                });
                cx.subscribe(&input, move |this, _, event, cx| match event {
                    InputEvent::Change => {
                        this.changed(cx);
                        this.choose(index, cx);
                    }
                    InputEvent::Focus => this.choose(index, cx),
                    _ => {}
                })
                .detach();
                input
            })
            .collect();
        Self { owner, id, name, colors, active: 0, picker, delete_asked: false, error: None }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        if let Some(colors) = self.colors(cx) {
            theme::preview(colors, cx);
        }
        cx.notify();
    }

    /// Shows this color in the picker; an unfinished one keeps the last.
    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active = index;
        if let Some(color) = parse_color(&self.colors[index].read(cx).value()) {
            let label = tr(ThemeColors::LABELS[index]);
            self.picker.update(cx, |picker, cx| picker.show(color, label, cx));
        }
        cx.notify();
    }

    /// Nothing while a field does not hold a color.
    fn colors(&self, cx: &App) -> Option<ThemeColors> {
        let mut values = [0; ThemeColors::LEN];
        for (value, input) in values.iter_mut().zip(&self.colors) {
            *value = parse_color(&input.read(cx).value())?;
        }
        Some(ThemeColors::from_values(values))
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(colors) = self.colors(cx) else {
            return;
        };
        let name = self.name.read(cx).value();
        let id = self.id;
        self.change(window, cx, move |themes| {
            CustomTheme::put(themes, id, &name, colors).map(UiTheme::Custom)
        });
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id else {
            return;
        };
        if !self.delete_asked {
            self.delete_asked = true;
            cx.notify();
            return;
        }
        self.change(window, cx, move |themes| {
            themes.retain(|theme| theme.id != id);
            Ok(UiTheme::default())
        });
    }

    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<CustomTheme>) -> anyhow::Result<UiTheme>,
    ) {
        let result = self.owner.update(cx, |app, cx| {
            let mut themes = app.preferences.themes.clone();
            let selected = change(&mut themes).map_err(|error| format!("{error:#}"))?;
            if app.save_appearance(selected, themes, cx) {
                Ok(())
            } else {
                Err("Settings are being saved. Try again in a moment.".to_owned())
            }
        });
        match result {
            Ok(Err(error)) => {
                self.error = Some(error);
                cx.notify();
            }
            _ => window.close_dialog(cx),
        }
    }
}

impl Render for ThemeDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (border, ring) = (cx.theme().border, cx.theme().ring);
        let radius = cx.theme().radius;
        let ready = self.colors(cx).is_some() && !self.name.read(cx).value().trim().is_empty();
        let field = |label: &'static str| {
            div()
                .w(px(210.))
                .flex()
                .items_center()
                .gap_2()
                .child(div().flex_1().min_w_0().text_sm().child(tr(label)))
        };
        let colors = ThemeColors::LABELS.into_iter().zip(&self.colors).enumerate().map(
            |(index, (label, input))| {
                let color = parse_color(&input.read(cx).value());
                field(label)
                    .child(
                        div()
                            .id(("theme-swatch", index))
                            .test_support()
                            .role(gpui::Role::Button)
                            .aria_label(format!("{}: {}", tr("Choose a color"), tr(label)))
                            .aria_selected(index == self.active)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(index, cx)))
                            .flex_none()
                            .size(px(22.))
                            .rounded(radius)
                            .border_2()
                            .border_color(if index == self.active { ring } else { border })
                            .when_some(color, |view, color| view.bg(rgb(color))),
                    )
                    .child(
                        div().w(px(92.)).child(
                            Input::new(input)
                                .id(("theme-color", index))
                                .aria_label(tr(label))
                                .small(),
                        ),
                    )
            },
        );
        let colors: Vec<_> = colors.collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_sm().child(tr("Name")))
                    .child(div().flex_1().child(
                        Input::new(&self.name).id("theme-name").aria_label(tr("Name")).small(),
                    )),
            )
            .child(div().flex().flex_wrap().justify_between().gap_2().children(colors))
            .child(
                div()
                    .text_sm()
                    .child(tr(format!("Choose: {}", ThemeColors::LABELS[self.active]))),
            )
            .child(self.picker.clone())
            .child(
                hint(
                    cx,
                    self.error.clone().unwrap_or_else(|| {
                        "Click a color, then choose it above or type a code like #1e1e2e. Text that would be hard to read is adjusted.".into()
                    }),
                )
                .text_xs(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(self.id.is_some(), |view| {
                        view.child(
                            Button::new("theme-delete")
                                .label(tr(if self.delete_asked { "Really delete?" } else { "Delete" }))
                                .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        Button::new("theme-save")
                            .primary()
                            .label(tr("Save"))
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

impl CaptureWorkspace {
    pub(super) fn render_theme(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.appearance_blocked();
        let selected = theme::selected(cx);
        let mut shown =
            vec![UiTheme::Classic, UiTheme::Shotlet, UiTheme::GitHubDark, UiTheme::GitHubLight];
        if !shown.contains(&selected) {
            shown.insert(0, selected);
        }
        let tiles: Vec<_> =
            shown.into_iter().map(|choice| self.theme_tile(choice, blocked, cx)).collect();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(div().ml(px(-4.)).flex().flex_wrap().gap_3().children(tiles))
            .child(
                row(cx, "Theme", "More dark and light themes, and your own.")
                    .child(theme_menu(cx, &self.preferences.themes, blocked)),
            )
    }

    /// An appearance as a small window in its own colors.
    fn theme_tile(
        &self,
        choice: UiTheme,
        disabled: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let palette = crate::ui::tokens::palette(choice, &self.preferences.themes);
        let chosen = theme::selected(cx) == choice;
        let colors = cx.theme().colors;
        let corner = px(theme::current(cx).panel_radius);
        let own = self.preferences.themes.iter().find(|own| UiTheme::Custom(own.id) == choice);
        let name =
            own.map_or_else(|| built_in_name(choice), |own| gpui::SharedString::from(own.name.clone()));
        let id = choice.label().map_or_else(|| "theme-own".into(), |label| format!("theme-{label}"));
        let line = |width: f32, height: f32, color: u32| {
            div().w(px(width)).h(px(height)).rounded(px(2.)).bg(rgb(color))
        };
        Button::new(gpui::SharedString::from(id))
            .ghost()
            .h_auto()
            .p_1()
            .disabled(disabled)
            .toggled(chosen)
            .accessibility_label(name.clone())
            .on_click(cx.listener(move |this, _, _, cx| this.choose_theme(choice, cx)))
            .child(
                div()
                    .w(px(128.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .h(px(72.))
                            .rounded(corner)
                            .overflow_hidden()
                            .border_2()
                            .border_color(if chosen { colors.ring } else { colors.border })
                            .bg(rgb(palette.background))
                            .flex()
                            .child(
                                div()
                                    .w(px(34.))
                                    .h_full()
                                    .rounded_l(corner - px(2.))
                                    .bg(rgb(palette.sidebar)),
                            )
                            .child(
                                div()
                                    .p_2()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(line(38., 8., palette.accent))
                                    .child(line(62., 22., palette.border)),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_ellipsis()
                            .when(!chosen, |name| name.text_color(colors.muted_foreground))
                            .child(name),
                    ),
            )
    }

    pub(super) fn render_own_themes(&self, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = self.appearance_blocked();
        let full = self.preferences.themes.len() >= CustomTheme::MAX;
        let own = self.own_theme(cx).is_some();
        row(
            cx,
            "Own themes",
            "Start with the colors of the chosen theme and change them. A theme is a small JSON file you can share.",
        )
        .child(ui_button(
            cx,
            "new-theme",
            "New…",
            blocked || full,
            false,
            cx.listener(|this, _, window, cx| this.open_theme_dialog(false, window, cx)),
        ))
        .when(own, |view| {
            view.child(ui_button(
                cx,
                "edit-theme",
                "Edit…",
                blocked,
                false,
                cx.listener(|this, _, window, cx| this.open_theme_dialog(true, window, cx)),
            ))
        })
        .child(ui_button(
            cx,
            "import-theme",
            "Import…",
            blocked || full,
            false,
            cx.listener(|this, _, _, cx| this.import_theme(cx)),
        ))
        .child(ui_button(
            cx,
            "export-theme",
            "Export…",
            blocked,
            false,
            cx.listener(|this, _, _, cx| this.export_theme(cx)),
        ))
    }

    fn appearance_blocked(&self) -> bool {
        self.settings_loading || self.settings_saving || self.output_directory.is_none()
    }

    fn own_theme(&self, cx: &App) -> Option<&CustomTheme> {
        let selected = theme::selected(cx);
        self.preferences.themes.iter().find(|theme| UiTheme::Custom(theme.id) == selected)
    }

    /// Name and colors of the chosen appearance.
    fn chosen_colors(&self, cx: &App) -> (String, ThemeColors) {
        match self.own_theme(cx) {
            Some(theme) => (theme.name.clone(), theme.colors),
            None => {
                let chosen = theme::selected(cx);
                (
                    chosen.label().unwrap_or("Classic").into(),
                    crate::ui::tokens::starting_colors(chosen),
                )
            }
        }
    }

    pub(crate) fn open_theme_dialog(
        &mut self,
        edit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (name, colors) = self.chosen_colors(cx);
        let id = self.own_theme(cx).map(|theme| theme.id).filter(|_| edit);
        let name = if edit { name } else { tr("My theme").to_string() };
        let owner = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            if window.has_active_dialog(cx) {
                return;
            }
            let content =
                cx.new(|cx| ThemeDialog::new(owner, id, name, colors, window, cx));
            window.open_dialog(cx, move |dialog, _, _| {
                dialog
                    .title(tr(if id.is_some() { "Edit theme" } else { "New theme" }))
                    .w(px(480.))
                    .child(content.clone())
            });
        });
    }

    /// Ends a file dialog or its work; saving is possible again.
    fn theme_file_done(&mut self, status: String, cx: &mut Context<Self>) {
        self.settings_saving = false;
        if !self.quitting {
            self.settings_status = status;
        }
        self.finish_quit_if_idle(cx);
        cx.notify();
    }

    pub(crate) fn import_theme(&mut self, cx: &mut Context<Self>) {
        if self.appearance_blocked() || self.quitting {
            return;
        }
        self.settings_saving = true;
        let dialog = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import theme (JSON)")),
        });
        cx.spawn(async move |this, cx| {
            let result = match dialog.await {
                Ok(Ok(Some(mut paths))) if paths.len() == 1 => {
                    let path = paths.remove(0);
                    cx.background_spawn(async move { CustomTheme::read_file(&path) })
                        .await
                        .map_err(|error| format!("Theme not imported: {error:#}"))
                }
                Ok(Ok(_)) => Err("Import canceled".into()),
                error => Err(format!("Import failed: {error:?}")),
            };
            this.update(cx, |this, cx| {
                let result = result.and_then(|(name, colors)| {
                    let mut themes = this.preferences.themes.clone();
                    CustomTheme::put(&mut themes, None, &name, colors)
                        .map(|id| (id, themes))
                        .map_err(|error| format!("Theme not imported: {error:#}"))
                });
                match result {
                    Ok((id, themes)) => {
                        this.settings_saving = false;
                        this.save_appearance(UiTheme::Custom(id), themes, cx);
                        this.finish_quit_if_idle(cx);
                    }
                    Err(status) => this.theme_file_done(status, cx),
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn export_theme(&mut self, cx: &mut Context<Self>) {
        let Some(directory) =
            self.output_directory.clone().filter(|_| !self.appearance_blocked() && !self.quitting)
        else {
            return;
        };
        self.settings_saving = true;
        let (name, colors) = self.chosen_colors(cx);
        let dialog = cx.prompt_for_new_path(&directory, Some(&CustomTheme::file_name(&name)));
        cx.spawn(async move |this, cx| {
            let status = match dialog.await {
                Ok(Ok(Some(mut path))) => {
                    if path.extension().is_none_or(|extension| extension.is_empty()) {
                        path.set_extension("json");
                    }
                    cx.background_spawn(async move {
                        match CustomTheme::write_file(&path, &name, colors) {
                            Ok(()) => format!("Theme exported · {}", path.display()),
                            Err(error) => format!("Theme not exported: {error:#}"),
                        }
                    })
                    .await
                }
                Ok(Ok(None)) => "Export canceled".into(),
                error => format!("Export dialog failed: {error:?}"),
            };
            this.update(cx, |this, cx| this.theme_file_done(status, cx)).ok();
        })
        .detach();
        cx.notify();
    }
}
