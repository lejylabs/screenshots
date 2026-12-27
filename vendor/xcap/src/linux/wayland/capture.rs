use image::RgbaImage;

use crate::{XCapResult, platform::impl_monitor::ImplMonitor};

use super::screencopy;

/// Local: only the native in-memory path. A failed screencopy is reported instead of
/// opening the portal picker and a recorder for a still image.
pub(crate) fn wayland_capture(
    monitor: &ImplMonitor,
    region: Option<[u32; 4]>,
) -> XCapResult<RgbaImage> {
    screencopy::capture(monitor, region)
}
