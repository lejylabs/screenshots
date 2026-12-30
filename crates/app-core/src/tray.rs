//! Native tray icon and menu. Create and drop on the UI event-loop thread.
use anyhow::Result;
use std::cell::Cell;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu},
};

pub use crate::tray_command::TrayCommand;
use crate::{
    CaptureHotkeys, TrayMenuState,
    tray_look::{TRAY_ICON_SIZE, TrayActivity},
    tray_menu::{MENU, Row},
};

const STOP_RECORDING: &str = "Stop recording";
const PAUSE: &str = "Pause";
const RESUME: &str = "Resume";

fn picture(activity: TrayActivity) -> Result<Icon> {
    let size = TRAY_ICON_SIZE as u32;
    Ok(Icon::from_rgba(activity.pixels(), size, size)?)
}

enum Item {
    Entry(TrayCommand, MenuItem),
    Check(TrayCommand, CheckMenuItem),
    Menu(Submenu),
}

pub struct SpikeTray {
    icon: TrayIcon,
    menu: Menu,
    /// Every entry with its English name.
    items: Vec<(&'static str, Item)>,
    /// First in the menu, only while something is recorded.
    stop: MenuItem,
    pause: MenuItem,
    recording_line: PredefinedMenuItem,
    recording: Cell<Option<bool>>,
    /// Whether the entry for an update is in the menu.
    update: Cell<bool>,
}

fn build(
    rows: &[Row],
    items: &mut Vec<(&'static str, Item)>,
    append: &dyn Fn(&dyn IsMenuItem) -> tray_icon::menu::Result<()>,
) -> Result<()> {
    for row in rows {
        match row {
            Row::Entry(command, name) => {
                let item = MenuItem::new(name, true, None);
                append(&item)?;
                items.push((name, Item::Entry(*command, item)));
            }
            Row::Check(command, name) => {
                let item = CheckMenuItem::new(name, true, false, None);
                append(&item)?;
                items.push((name, Item::Check(*command, item)));
            }
            Row::Menu(name, rows) => {
                let menu = Submenu::new(name, true);
                append(&menu)?;
                build(rows, items, &|item| menu.append(item))?;
                items.push((name, Item::Menu(menu)));
            }
            Row::Separator => append(&PredefinedMenuItem::separator())?,
        }
    }
    Ok(())
}

impl SpikeTray {
    pub fn new() -> Result<Self> {
        #[cfg(target_os = "windows")]
        crate::apply_native_menus(true);
        let menu = Menu::new();
        let mut items = Vec::new();
        build(MENU, &mut items, &|item| menu.append(item))?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("Shotlet")
            .with_icon(picture(TrayActivity::Idle)?)
            .with_menu(Box::new(menu.clone()))
            // Left clicks take a screenshot or open the window; the menu belongs to the right button.
            .with_menu_on_left_click(false)
            .build()?;
        let tray = Self {
            icon,
            menu,
            items,
            stop: MenuItem::new(STOP_RECORDING, true, None),
            pause: MenuItem::new(PAUSE, true, None),
            recording_line: PredefinedMenuItem::separator(),
            recording: Cell::new(None),
            update: Cell::new(true),
        };
        tray.update_menu(TrayMenuState::default(), str::to_owned);
        tray.mark_first();
        Ok(tray)
    }

    /// The first entry is bold: ending a recording, otherwise what a click on the icon does.
    fn mark_first(&self) {
        #[cfg(target_os = "windows")]
        {
            use tray_icon::menu::ContextMenu as _;
            use windows_sys::Win32::UI::WindowsAndMessaging::SetMenuDefaultItem;
            // SAFETY: The menu lives as long as this value; a refused call changes nothing.
            unsafe { SetMenuDefaultItem(self.menu.hpopupmenu() as _, 0, 1) };
        }
    }

    pub fn take_commands(&self) -> Vec<TrayCommand> {
        MenuEvent::receiver()
            .try_iter()
            .filter_map(|event| self.command(event))
            .collect()
    }

    pub fn update_menu(&self, state: TrayMenuState, translate: fn(&str) -> String) {
        for (_, item) in &self.items {
            match item {
                Item::Entry(command, item) => item.set_enabled(state.enabled(*command)),
                Item::Check(command, item) => {
                    item.set_enabled(state.enabled(*command));
                    item.set_checked(state.checked(*command));
                }
                Item::Menu(_) => {}
            }
        }
        self.show_update(state.visible(TrayCommand::Update));
        let before = self.recording.replace(state.recording);
        if before != state.recording {
            self.name_pause(translate);
        }
        if before.is_some() == state.recording.is_some() {
            return;
        }
        let rows: [&dyn IsMenuItem; 3] = [&self.stop, &self.pause, &self.recording_line];
        let changed = if state.recording.is_some() {
            self.menu.insert_items(&rows, 0)
        } else {
            rows.into_iter().try_for_each(|row| self.menu.remove(row))
        };
        if let Err(error) = changed {
            tracing::warn!(%error, "the tray menu was not changed");
        }
        self.mark_first();
    }

    fn show_update(&self, show: bool) {
        if self.update.replace(show) == show {
            return;
        }
        let Some(item) = self.items.iter().find_map(|(_, item)| match item {
            Item::Entry(TrayCommand::Update, item) => Some(item),
            _ => None,
        }) else {
            return;
        };
        let changed = if show {
            // Above the line and Quit, which end the menu.
            self.menu.insert(item, self.menu.items().len() - 2)
        } else {
            self.menu.remove(item)
        };
        if let Err(error) = changed {
            tracing::warn!(%error, "the tray menu was not changed");
        }
    }

    /// Shows every entry in the chosen language, starting from the English names.
    pub fn translate(&self, translate: fn(&str) -> String) {
        for (name, item) in &self.items {
            let name = translate(name);
            match item {
                Item::Entry(_, item) => item.set_text(name),
                Item::Check(_, item) => item.set_text(name),
                Item::Menu(item) => item.set_text(name),
            }
        }
        self.stop.set_text(translate(STOP_RECORDING));
        self.name_pause(translate);
    }

    fn name_pause(&self, translate: fn(&str) -> String) {
        let paused = self.recording.get() == Some(true);
        self.pause.set_text(translate(if paused { RESUME } else { PAUSE }));
    }

    /// The global shortcuts beside the entries that do the same.
    pub fn show_shortcuts(&self, shortcuts: &CaptureHotkeys) {
        for (_, item) in &self.items {
            let Item::Entry(command, item) = item else {
                continue;
            };
            let index = match command {
                TrayCommand::Capture => 0,
                TrayCommand::Region => 1,
                TrayCommand::EditRegion => 2,
                TrayCommand::RepeatRegion => 4,
                _ => continue,
            };
            // A key without a name in menus is only missing there.
            let keys = shortcuts.0.get(index).and_then(|keys| keys.parse().ok());
            if let Err(error) = item.set_accelerator(keys) {
                tracing::warn!(%error, "a shortcut is not shown in the tray menu");
            }
        }
    }

    /// Icon and hint for what the program does at the moment.
    pub fn show_activity(&self, activity: TrayActivity, hint: &str) -> Result<()> {
        self.icon.set_icon(Some(picture(activity)?))?;
        self.icon.set_tooltip(Some(hint))?;
        Ok(())
    }

    pub fn command(&self, event: MenuEvent) -> Option<TrayCommand> {
        if event.id == *self.stop.id() {
            return Some(TrayCommand::StopRecording);
        }
        if event.id == *self.pause.id() {
            return Some(TrayCommand::PauseRecording);
        }
        self.items.iter().find_map(|(_, item)| match item {
            Item::Entry(command, item) => (event.id == *item.id()).then_some(*command),
            Item::Check(command, item) => (event.id == *item.id()).then_some(*command),
            Item::Menu(_) => None,
        })
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    fn entry(tray: &SpikeTray, wanted: TrayCommand) -> &MenuItem {
        tray.items
            .iter()
            .find_map(|(_, item)| match item {
                Item::Entry(command, item) if *command == wanted => Some(item),
                _ => None,
            })
            .unwrap()
    }

    #[test]
    #[ignore = "creates a real Windows tray icon"]
    fn tray_creation_and_cleanup() -> Result<()> {
        let tray = SpikeTray::new()?;
        assert!(tray.take_commands().is_empty());
        for wanted in [
            TrayCommand::RepeatRegion,
            TrayCommand::ActiveWindow,
            TrayCommand::ActiveDisplay,
            TrayCommand::Quit,
        ] {
            let id = entry(&tray, wanted).id().clone();
            assert_eq!(tray.command(MenuEvent { id }), Some(wanted));
        }
        let repeat = entry(&tray, TrayCommand::RepeatRegion);
        assert!(!repeat.is_enabled());
        tray.update_menu(TrayMenuState { region: true, ..Default::default() }, str::to_owned);
        assert!(repeat.is_enabled());
        let rows = tray.menu.items().len();
        tray.update_menu(
            TrayMenuState { recording: Some(false), ..Default::default() },
            str::to_owned,
        );
        assert_eq!(tray.menu.items().len(), rows + 3);
        assert!(!repeat.is_enabled());
        tray.update_menu(TrayMenuState::default(), str::to_owned);
        assert_eq!(tray.menu.items().len(), rows);
        let update = entry(&tray, TrayCommand::Update).id().clone();
        assert!(tray.menu.items().iter().all(|item| *item.id() != update));
        for recording in [None, Some(false)] {
            tray.update_menu(TrayMenuState { update: true, recording, ..Default::default() }, str::to_owned);
            let items = tray.menu.items();
            assert_eq!(*items[items.len() - 3].id(), update);
            tray.update_menu(TrayMenuState::default(), str::to_owned);
            assert_eq!(tray.menu.items().len(), rows);
        }
        tray.show_shortcuts(&CaptureHotkeys::default());
        drop(tray);
        Ok(())
    }
}
