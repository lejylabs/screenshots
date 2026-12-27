use image::RgbaImage;

use crate::{XCapError, XCapResult};

use super::{
    bridge,
    impl_monitor::ImplMonitor,
    wayland::{
        self, gnome, screencopy,
        window::{WaylandWindow, WindowSource},
    },
    x11::window::X11Window,
};

#[derive(Debug, Clone)]
pub(crate) enum ImplWindow {
    X11(X11Window),
    Wayland(WaylandWindow),
}

impl ImplWindow {
    pub fn all() -> XCapResult<Vec<Self>> {
        // Local: only X11/XWayland windows. The application captures Wayland windows through
        // the portal and cannot use handles from desktop-specific bridges.
        Ok(X11Window::all()?.into_iter().map(Self::X11).collect())
    }

    pub fn id(&self) -> XCapResult<u32> {
        match self {
            Self::X11(window) => window.id(),
            Self::Wayland(window) => Ok(window.id),
        }
    }

    pub fn app_name(&self) -> XCapResult<String> {
        match self {
            Self::X11(window) => window.app_name(),
            Self::Wayland(window) => Ok(window.app_id.clone()),
        }
    }

    pub fn title(&self) -> XCapResult<String> {
        match self {
            Self::X11(window) => window.title(),
            Self::Wayland(window) => Ok(window.title.clone()),
        }
    }

    pub fn is_focused(&self) -> XCapResult<bool> {
        match self {
            Self::X11(window) => window.is_focused(),
            Self::Wayland(window) => Ok(window.state.ok_or(XCapError::NotSupported)?.activated),
        }
    }

    pub fn is_minimized(&self) -> XCapResult<bool> {
        match self {
            Self::X11(window) => window.is_minimized(),
            Self::Wayland(window) => Ok(window.state.ok_or(XCapError::NotSupported)?.minimized),
        }
    }

    pub fn is_maximized(&self) -> XCapResult<bool> {
        match self {
            Self::X11(window) => window.is_maximized(),
            Self::Wayland(window) => Ok(window.state.ok_or(XCapError::NotSupported)?.maximized),
        }
    }

    pub fn pid(&self) -> XCapResult<u32> {
        match self {
            Self::X11(window) => window.pid(),
            Self::Wayland(window) => window.pid.ok_or(XCapError::NotSupported),
        }
    }

    pub fn current_monitor(&self) -> XCapResult<ImplMonitor> {
        match self {
            Self::X11(window) => window.current_monitor(),
            Self::Wayland(window) if matches!(window.source, WindowSource::Gnome { .. }) => {
                gnome::current_monitor(window).map(ImplMonitor::Wayland)
            }
            Self::Wayland(window) => {
                let id = window.monitor_id.ok_or(XCapError::NotSupported)?;
                screencopy::monitors()?
                    .into_iter()
                    .find(|monitor| monitor.id == id)
                    .map(ImplMonitor::Wayland)
                    .ok_or(XCapError::NotSupported)
            }
        }
    }

    pub fn x(&self) -> XCapResult<i32> {
        match self {
            Self::X11(window) => window.x(),
            Self::Wayland(window) => window
                .position
                .map(|(x, _)| x)
                .ok_or(XCapError::NotSupported),
        }
    }

    pub fn y(&self) -> XCapResult<i32> {
        match self {
            Self::X11(window) => window.y(),
            Self::Wayland(window) => window
                .position
                .map(|(_, y)| y)
                .ok_or(XCapError::NotSupported),
        }
    }

    pub fn z(&self) -> XCapResult<i32> {
        match self {
            Self::X11(window) => window.z(),
            Self::Wayland(window) => window.z.ok_or(XCapError::NotSupported),
        }
    }

    pub fn width(&self) -> XCapResult<u32> {
        match self {
            Self::X11(window) => window.width(),
            Self::Wayland(window) => window
                .size
                .map(|(width, _)| width)
                .ok_or(XCapError::NotSupported),
        }
    }

    pub fn height(&self) -> XCapResult<u32> {
        match self {
            Self::X11(window) => window.height(),
            Self::Wayland(window) => window
                .size
                .map(|(_, height)| height)
                .ok_or(XCapError::NotSupported),
        }
    }

    pub fn capture_image(&self) -> XCapResult<RgbaImage> {
        match self {
            Self::X11(window) => window.capture_image(),
            Self::Wayland(window) => match &window.source {
                WindowSource::Bridge {
                    handle,
                    can_capture,
                } => {
                    if *can_capture {
                        bridge::capture(handle)
                    } else {
                        Err(XCapError::NotSupported)
                    }
                }
                WindowSource::ForeignToplevel => screencopy::capture_window(window.id),
                WindowSource::Gnome { shell_owner } => {
                    gnome::capture_window(shell_owner, window.id)
                }
            },
        }
    }
}
