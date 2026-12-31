//! The building blocks of the interface, drawn directly with GPUI.
//!
//! [`tokens`] holds every color, distance, size and duration, [`Theme`] turns them
//! into what GPUI draws with, and one file per control does the rest. `gpui-base`
//! supplies behavior without looks: text input, focus order, keys and the roles for
//! screen readers. Only what the app uses is built here.
mod button;
mod command;
mod context_menu;
mod dialog;
mod empty;
pub(crate) mod icon;
mod input;
mod kbd;
mod menu;
mod native_menu;
mod notification;
mod popover;
mod progress;
mod root;
mod scroll;
mod settings;
#[cfg(target_os = "windows")]
mod slider;
mod status_bar;
mod style;
#[cfg(test)]
pub(crate) mod test;
mod theme;
mod title_bar;
mod toggle;
pub mod tokens;
mod tooltip;
mod window_border;

pub use button::Button;
pub use command::{Command, CommandGroup, CommandItem, CommandState};
pub use context_menu::ContextMenuExt;
pub use empty::Empty;
pub use gpui_base::{
    Disableable, Selectable, TextView,
};
pub use icon::{Icon, IconName};
pub use input::{Input, InputEvent, InputState, TextArea, TextAreaState};
pub use kbd::Kbd;
pub use menu::{DropdownMenu, PopupMenu, PopupMenuItem};
pub use notification::Notification;
pub use popover::Popover;
pub use progress::Progress;
pub use root::WindowExt;
pub use scroll::ScrollableElement;
pub use settings::{CONTENT as SETTINGS_WIDTH, SettingGroup, SettingItem, SettingPage, Settings};
#[cfg(target_os = "windows")]
pub use slider::{Slider, SliderEvent, SliderState};
pub use status_bar::StatusBar;
pub use style::{Sizable, Size};
pub use theme::{ActiveTheme, Theme};
pub use title_bar::{HEIGHT as TITLE_BAR_HEIGHT, TitleBar};
pub use toggle::{Checkbox, RadioGroup, Switch};
pub use tooltip::{Tooltip, TooltipExt};

/// Sets up keys and window layers. Runs once, before the first window.
pub(crate) fn init(cx: &mut gpui::App) {
    gpui_base::init(cx);
    root::init(cx);
    menu::init(cx);
    context_menu::init(cx);
    command::init(cx);
}
