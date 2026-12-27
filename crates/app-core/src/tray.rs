//! Windows tray commands. Create and drop on the UI event-loop thread.
use anyhow::Result;
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

pub use crate::tray_command::TrayCommand;

const CAPTURE: &str = "Primary display";
const REGION: &str = "Region";
const EDIT_REGION: &str = "New screenshot";
const ACTIVE_WINDOW: &str = "Active window, delayed";
const ACTIVE_DISPLAY: &str = "Active display, delayed";
const REPEAT_REGION: &str = "Last region again";
const SCREEN_TEXT: &str = "Copy text from screen";
const SCREEN_COLOR: &str = "Copy a color";
const SCROLL: &str = "Scrolling capture";
const RECORD_VIDEO: &str = "Record video";
const STOP_RECORDING: &str = "Stop recording";
const RECORD_GIF: &str = "Record GIF";
const OPEN_FOLDER: &str = "Open screenshot folder";
const UPLOAD_LATEST: &str = "Upload latest image";
const SHOW: &str = "Open screenshots";
const QUIT: &str = "Quit";

pub struct SpikeTray {
    _icon: TrayIcon,
    capture: MenuItem,
    region: MenuItem,
    edit_region: MenuItem,
    active_window: MenuItem,
    active_display: MenuItem,
    repeat_region: MenuItem,
    screen_text: MenuItem,
    screen_color: MenuItem,
    scroll: MenuItem,
    record_video: MenuItem,
    record_gif: MenuItem,
    open_folder: MenuItem,
    upload_latest: MenuItem,
    show: MenuItem,
    quit: MenuItem,
}

impl SpikeTray {
    pub fn new() -> Result<Self> {
        #[cfg(target_os = "windows")]
        crate::apply_native_menus(crate::UiTheme::Dark.is_dark());
        let menu = Menu::new();
        let capture = MenuItem::new(CAPTURE, true, None);
        let region = MenuItem::new(REGION, true, None);
        let edit_region = MenuItem::new(EDIT_REGION, true, None);
        let active_window = MenuItem::new(ACTIVE_WINDOW, true, None);
        let active_display = MenuItem::new(ACTIVE_DISPLAY, true, None);
        let repeat_region = MenuItem::new(REPEAT_REGION, false, None);
        let screen_text = MenuItem::new(SCREEN_TEXT, true, None);
        let screen_color = MenuItem::new(SCREEN_COLOR, true, None);
        let scroll = MenuItem::new(SCROLL, true, None);
        let record_video = MenuItem::new(RECORD_VIDEO, true, None);
        let record_gif = MenuItem::new(RECORD_GIF, true, None);
        let open_folder = MenuItem::new(OPEN_FOLDER, true, None);
        let upload_latest = MenuItem::new(UPLOAD_LATEST, true, None);
        let show = MenuItem::new(SHOW, true, None);
        let quit = MenuItem::new(QUIT, true, None);
        menu.append_items(&[
            &edit_region,
            &region,
            &capture,
            &active_window,
            &active_display,
            &repeat_region,
        ])?;
        // Only Windows can scroll and record an area so far.
        #[cfg(target_os = "windows")]
        menu.append_items(&[
            &scroll,
            &PredefinedMenuItem::separator(),
            &record_video,
            &record_gif,
        ])?;
        menu.append_items(&[
            &PredefinedMenuItem::separator(),
            &screen_text,
            &screen_color,
            &PredefinedMenuItem::separator(),
            &upload_latest,
            &open_folder,
            &show,
            &quit,
        ])?;
        // A simple camera frame for the prototype; no external asset needed.
        let mut pixels = vec![0; 32 * 32 * 4];
        for y in 6..26 {
            for x in 3..29 {
                let lens = (x as i32 - 16).pow(2) + (y as i32 - 16).pow(2) < 36;
                let color = if lens {
                    [24, 24, 24, 255]
                } else {
                    [96, 165, 250, 255]
                };
                pixels[(y * 32 + x) * 4..(y * 32 + x + 1) * 4].copy_from_slice(&color);
            }
        }
        let icon = TrayIconBuilder::new()
            .with_tooltip("screenshots")
            .with_icon(Icon::from_rgba(pixels, 32, 32)?)
            .with_menu(Box::new(menu))
            // Left clicks take a screenshot or open the window; the menu belongs to the right button.
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            _icon: icon,
            capture,
            region,
            edit_region,
            active_window,
            active_display,
            repeat_region,
            screen_text,
            screen_color,
            scroll,
            record_video,
            record_gif,
            open_folder,
            upload_latest,
            show,
            quit,
        })
    }

    pub fn take_commands(&self) -> Vec<TrayCommand> {
        MenuEvent::receiver()
            .try_iter()
            .filter_map(|event| self.command(event))
            .collect()
    }

    pub fn set_repeat_region_available(&self, available: bool) {
        self.repeat_region.set_enabled(available);
    }

    /// Shows every entry in the chosen language, starting from the English names.
    pub fn translate(&self, translate: fn(&str) -> String) {
        for (item, name) in [
            (&self.capture, CAPTURE),
            (&self.region, REGION),
            (&self.edit_region, EDIT_REGION),
            (&self.active_window, ACTIVE_WINDOW),
            (&self.active_display, ACTIVE_DISPLAY),
            (&self.repeat_region, REPEAT_REGION),
            (&self.screen_text, SCREEN_TEXT),
            (&self.screen_color, SCREEN_COLOR),
            (&self.scroll, SCROLL),
            (
                &self.record_video,
                // The other entry is off exactly while something is recorded.
                if self.record_gif.is_enabled() { RECORD_VIDEO } else { STOP_RECORDING },
            ),
            (&self.record_gif, RECORD_GIF),
            (&self.open_folder, OPEN_FOLDER),
            (&self.upload_latest, UPLOAD_LATEST),
            (&self.show, SHOW),
            (&self.quit, QUIT),
        ] {
            item.set_text(translate(name));
        }
    }

    /// While recording, one entry ends it.
    pub fn set_recording(&self, recording: bool, translate: fn(&str) -> String) {
        self.record_video
            .set_text(translate(if recording { STOP_RECORDING } else { RECORD_VIDEO }));
        self.record_gif.set_enabled(!recording);
    }

    pub fn command(&self, event: MenuEvent) -> Option<TrayCommand> {
        if event.id == *self.capture.id() {
            Some(TrayCommand::Capture)
        } else if event.id == *self.region.id() {
            Some(TrayCommand::Region)
        } else if event.id == *self.edit_region.id() {
            Some(TrayCommand::EditRegion)
        } else if event.id == *self.active_window.id() {
            Some(TrayCommand::ActiveWindow)
        } else if event.id == *self.active_display.id() {
            Some(TrayCommand::ActiveDisplay)
        } else if event.id == *self.repeat_region.id() {
            Some(TrayCommand::RepeatRegion)
        } else if event.id == *self.screen_text.id() {
            Some(TrayCommand::ScreenText)
        } else if event.id == *self.screen_color.id() {
            Some(TrayCommand::ScreenColor)
        } else if event.id == *self.scroll.id() {
            Some(TrayCommand::Scroll)
        } else if event.id == *self.record_video.id() {
            Some(TrayCommand::RecordVideo)
        } else if event.id == *self.record_gif.id() {
            Some(TrayCommand::RecordGif)
        } else if event.id == *self.open_folder.id() {
            Some(TrayCommand::OpenFolder)
        } else if event.id == *self.upload_latest.id() {
            Some(TrayCommand::UploadLatest)
        } else if event.id == *self.show.id() {
            Some(TrayCommand::Show)
        } else if event.id == *self.quit.id() {
            Some(TrayCommand::Quit)
        } else {
            None
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    #[test]
    #[ignore = "creates a real Windows tray icon"]
    fn tray_creation_and_cleanup() -> Result<()> {
        let tray = SpikeTray::new()?;
        assert!(tray.take_commands().is_empty());
        assert!(!tray.repeat_region.is_enabled());
        tray.set_repeat_region_available(true);
        assert!(tray.repeat_region.is_enabled());
        assert_eq!(
            tray.command(MenuEvent {
                id: tray.repeat_region.id().clone()
            }),
            Some(TrayCommand::RepeatRegion)
        );
        tray.set_repeat_region_available(false);
        assert!(!tray.repeat_region.is_enabled());
        assert_eq!(
            tray.command(MenuEvent {
                id: tray.active_window.id().clone()
            }),
            Some(TrayCommand::ActiveWindow)
        );
        assert_eq!(
            tray.command(MenuEvent {
                id: tray.active_display.id().clone()
            }),
            Some(TrayCommand::ActiveDisplay)
        );
        drop(tray);
        Ok(())
    }
}
