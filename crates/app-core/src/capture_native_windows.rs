use crate::capture_windows_admission::{Admission, Proof};
use crate::{
    CaptureCursor, CaptureMonitorBinding, CaptureMonitorIdentity, CaptureOptions,
    CaptureWindowFrame, DisplayInfo, capture_options::CaptureCursorImage,
};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Devices::Display::*,
    Foundation::{POINT, RECT},
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};
#[path = "capture_native_windows_geometry.rs"]
mod geometry;
#[path = "capture_native_windows_hdr.rs"]
mod hdr;
pub(super) use geometry::{TopologyGuard, monitor_geometry};

pub(crate) struct DpiScope(DPI_AWARENESS_CONTEXT);
fn enter_dpi_context(
    mut set: impl FnMut(DPI_AWARENESS_CONTEXT) -> DPI_AWARENESS_CONTEXT,
) -> Result<DPI_AWARENESS_CONTEXT> {
    for context in [
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE,
    ] {
        let previous = set(context);
        if !previous.is_null() {
            return Ok(previous);
        }
    }
    anyhow::bail!("Cannot enter physical-pixel capture DPI context")
}
#[cfg(test)]
#[test]
fn per_monitor_scope_falls_back_without_using_unaware_or_system_scaling() {
    let previous = DPI_AWARENESS_CONTEXT_SYSTEM_AWARE;
    let mut attempted = Vec::new();
    assert_eq!(
        enter_dpi_context(|context| {
            attempted.push(context);
            if context == DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE {
                previous
            } else {
                null_mut()
            }
        })
        .unwrap(),
        previous
    );
    assert_eq!(
        attempted,
        [
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE
        ]
    );
    assert!(enter_dpi_context(|_| null_mut()).is_err());
}
impl DpiScope {
    pub fn new() -> Result<Self> {
        // PMv1 preserves physical coordinates on Windows 10 1607, before PMv2.
        Ok(Self(enter_dpi_context(|context| unsafe {
            SetThreadDpiAwarenessContext(context)
        })?))
    }
}
impl Drop for DpiScope {
    fn drop(&mut self) {
        unsafe {
            SetThreadDpiAwarenessContext(self.0);
        }
    }
}
fn wide(value: &[u16]) -> Result<String> {
    let end = value
        .iter()
        .position(|value| *value == 0)
        .context("Native display name is not terminated")?;
    Ok(String::from_utf16(&value[..end])?)
}
pub(super) fn display_identities(displays: &[DisplayInfo]) -> Result<Vec<CaptureMonitorIdentity>> {
    let mut path_count = 0;
    let mut mode_count = 0;
    ensure!(
        unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
        } == 0,
        "Cannot enumerate active display identities"
    );
    ensure!(
        (1..=64).contains(&path_count) && mode_count <= 256,
        "Native display identity metadata exceeds its bound"
    );
    let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
    let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
    let capacity = (path_count, mode_count);
    ensure!(
        unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                null_mut(),
            )
        } == 0
            && path_count <= capacity.0
            && mode_count <= capacity.1,
        "Display topology changed during identity enumeration"
    );
    paths.truncate(path_count as usize);
    let monitors = xcap::Monitor::all()?;
    ensure!(
        monitors.len() <= 32,
        "Native monitor enumeration exceeds 32 displays"
    );
    let mut result = Vec::with_capacity(displays.len());
    for display in displays {
        let monitor = monitors
            .iter()
            .find(|monitor| monitor.id().is_ok_and(|id| id.to_string() == display.id))
            .context("Native display disappeared")?;
        let gdi_name = monitor.name()?;
        let mut matches = Vec::new();
        for path in &paths {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: path.sourceInfo.adapterId,
                    id: path.sourceInfo.id,
                },
                ..Default::default()
            };
            ensure!(
                unsafe { DisplayConfigGetDeviceInfo(&mut source.header) } == 0,
                "Cannot resolve source display identity"
            );
            if !wide(&source.viewGdiDeviceName)?.eq_ignore_ascii_case(&gdi_name) {
                continue;
            }
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: path.targetInfo.adapterId,
                    id: path.targetInfo.id,
                },
                ..Default::default()
            };
            ensure!(
                unsafe { DisplayConfigGetDeviceInfo(&mut target.header) } == 0,
                "Cannot resolve physical display identity"
            );
            let device = wide(&target.monitorDevicePath)?;
            ensure!(
                !device.is_empty() && device.len() <= 960,
                "Physical display identity is unavailable"
            );
            matches.push(format!("windows:{}", device.to_lowercase()));
        }
        ensure!(
            matches.len() == 1,
            "Native display identity is unavailable or ambiguous (including mirrored outputs)"
        );
        result.push(CaptureMonitorIdentity {
            display_id: display.id.clone(),
            binding: CaptureMonitorBinding::Physical {
                key: matches.pop().unwrap(),
            },
        });
    }
    Ok(result)
}
pub(super) fn validate_options(options: &CaptureOptions, window: bool) -> Result<()> {
    if window {
        super::validate_native_window_policy(options, true, true, false, false)?;
    }
    Ok(())
}
pub(super) fn validate_template_session() -> Result<()> {
    Ok(())
}

struct Bitmap(HBITMAP);
impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}
struct DeviceContext(HDC);
impl Drop for DeviceContext {
    fn drop(&mut self) {
        unsafe {
            ReleaseDC(null_mut(), self.0);
        }
    }
}
fn bitmap_size(bitmap: HBITMAP) -> Result<(u32, u32)> {
    let mut info = BITMAP::default();
    ensure!(
        unsafe {
            GetObjectW(
                bitmap,
                size_of::<BITMAP>() as i32,
                (&mut info as *mut BITMAP).cast(),
            )
        } == size_of::<BITMAP>() as i32,
        "Cannot read native cursor bitmap metadata"
    );
    ensure!(
        (1..=1024).contains(&info.bmWidth) && (1..=2048).contains(&info.bmHeight),
        "Native cursor exceeds its bitmap bound"
    );
    Ok((info.bmWidth as u32, info.bmHeight as u32))
}
fn color_bitmap(dc: HDC, bitmap: HBITMAP, width: u32, height: u32) -> Result<RgbaImage> {
    ensure!(height <= 1024, "Native cursor exceeds 1024×1024");
    let mut bytes = vec![0; width as usize * height as usize * 4];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        },
        ..Default::default()
    };
    ensure!(
        unsafe {
            GetDIBits(
                dc,
                bitmap,
                0,
                height,
                bytes.as_mut_ptr().cast(),
                &mut info,
                DIB_RGB_COLORS,
            )
        } == height as i32,
        "Cannot read native color cursor bitmap"
    );
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(width, height, bytes).context("Invalid native color cursor backing")
}
#[repr(C)]
struct MaskInfo {
    header: BITMAPINFOHEADER,
    colors: [RGBQUAD; 2],
}
fn mask_bitmap(dc: HDC, bitmap: HBITMAP, width: u32, height: u32) -> Result<(Vec<u8>, usize)> {
    let stride = (width as usize).div_ceil(32) * 4;
    let mut bytes = vec![0; stride * height as usize];
    let mut info = MaskInfo {
        header: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 1,
            biCompression: BI_RGB,
            biClrUsed: 2,
            ..Default::default()
        },
        colors: [
            RGBQUAD::default(),
            RGBQUAD {
                rgbBlue: 255,
                rgbGreen: 255,
                rgbRed: 255,
                rgbReserved: 0,
            },
        ],
    };
    ensure!(
        unsafe {
            GetDIBits(
                dc,
                bitmap,
                0,
                height,
                bytes.as_mut_ptr().cast(),
                (&mut info as *mut MaskInfo).cast(),
                DIB_RGB_COLORS,
            )
        } == height as i32,
        "Cannot read native cursor mask bitmap"
    );
    Ok((bytes, stride))
}
pub(super) fn apply_cursor(image: &mut RgbaImage, origin_x: i32, origin_y: i32) -> Result<()> {
    let _dpi = DpiScope::new()?;
    let mut cursor = CURSORINFO {
        cbSize: size_of::<CURSORINFO>() as u32,
        ..Default::default()
    };
    ensure!(
        unsafe { GetCursorInfo(&mut cursor) } != 0,
        "Cannot query native cursor"
    );
    if cursor.flags & CURSOR_SHOWING == 0 {
        return Ok(());
    }
    draw_cursor(
        image,
        cursor.hCursor,
        [cursor.ptScreenPos.x, cursor.ptScreenPos.y],
        [origin_x, origin_y],
    )
}
fn draw_cursor(
    image: &mut RgbaImage,
    handle: HCURSOR,
    [screen_x, screen_y]: [i32; 2],
    [origin_x, origin_y]: [i32; 2],
) -> Result<()> {
    let icon = Icon(unsafe { CopyIcon(handle) });
    if icon.0.is_null() {
        // No pointer is set, or its program closed in the meantime: nothing to draw.
        return Ok(());
    }
    let mut info = ICONINFO::default();
    ensure!(
        unsafe { GetIconInfo(icon.0, &mut info) } != 0,
        "Cannot query native cursor hotspot"
    );
    let mask = Bitmap(info.hbmMask);
    let color = Bitmap(info.hbmColor);
    let (width, mask_height) = bitmap_size(mask.0)?;
    let height = if color.0.is_null() {
        ensure!(
            mask_height.is_multiple_of(2),
            "Invalid monochrome cursor mask"
        );
        mask_height / 2
    } else {
        let dimensions = bitmap_size(color.0)?;
        ensure!(
            dimensions == (width, mask_height),
            "Mismatched native cursor mask"
        );
        dimensions.1
    };
    ensure!(
        height > 0 && height <= 1024 && info.xHotspot < width && info.yHotspot < height,
        "Invalid native cursor dimensions/hotspot"
    );
    let dc = DeviceContext(unsafe { GetDC(null_mut()) });
    ensure!(!dc.0.is_null(), "Cannot acquire cursor bitmap context");
    let mut pixels = if color.0.is_null() {
        None
    } else {
        Some(color_bitmap(dc.0, color.0, width, height)?)
    };
    if pixels
        .as_ref()
        .is_some_and(|pixels| pixels.pixels().any(|pixel| pixel[3] != 0))
    {
        let mut pixels = pixels.take().unwrap();
        // Windows keeps the colors of a pointer apart from its alpha.
        for pixel in pixels.pixels_mut() {
            let alpha = u16::from(pixel[3]);
            for channel in &mut pixel.0[..3] {
                *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
            }
        }
        return CaptureCursorImage {
            pixels,
            screen_x,
            screen_y,
            hotspot_x: info.xHotspot,
            hotspot_y: info.yHotspot,
        }
        .compose(image, origin_x, origin_y);
    }
    let (mask, stride) = mask_bitmap(dc.0, mask.0, width, mask_height)?;
    let left = i64::from(screen_x) - i64::from(info.xHotspot) - i64::from(origin_x);
    let top = i64::from(screen_y) - i64::from(info.yHotspot) - i64::from(origin_y);
    crate::capture_options::compose_mask_cursor(
        image,
        (left, top),
        width,
        height,
        &mask,
        stride,
        pixels.as_ref(),
    )
}
fn geometry(window: &xcap::Window) -> Result<([i32; 4], [i32; 4], u32)> {
    let hwnd = window.id()? as usize as windows_sys::Win32::Foundation::HWND;
    let mut frame = RECT::default();
    ensure!(
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                (&mut frame as *mut RECT).cast(),
                size_of::<RECT>() as u32,
            )
        } >= 0,
        "Cannot query physical native window frame"
    );
    let mut client = RECT::default();
    ensure!(
        unsafe { GetClientRect(hwnd, &mut client) } != 0,
        "Cannot query native client bounds"
    );
    let mut start = POINT {
        x: client.left,
        y: client.top,
    };
    let mut end = POINT {
        x: client.right,
        y: client.bottom,
    };
    ensure!(
        unsafe { ClientToScreen(hwnd, &mut start) } != 0
            && unsafe { ClientToScreen(hwnd, &mut end) } != 0,
        "Cannot map native client coordinates"
    );
    Ok((
        [frame.left, frame.top, frame.right, frame.bottom],
        [start.x, start.y, end.x, end.y],
        window.pid()?,
    ))
}
/// Moves the rows of `area` to the front of the same buffer; a window without its frame is nearly
/// as large as the window, so a copy would need the memory twice.
fn crop_in_place(image: RgbaImage, area: crate::PixelRegion) -> Result<RgbaImage> {
    ensure!(
        u64::from(area.x) + u64::from(area.width) <= u64::from(image.width())
            && u64::from(area.y) + u64::from(area.height) <= u64::from(image.height()),
        "The area is outside the captured window"
    );
    let source_row = image.width() as usize * 4;
    let row = area.width as usize * 4;
    let mut pixels = image.into_raw();
    for y in 0..area.height as usize {
        let start = (area.y as usize + y) * source_row + area.x as usize * 4;
        pixels.copy_within(start..start + row, y * row);
    }
    pixels.truncate(area.height as usize * row);
    RgbaImage::from_raw(area.width, area.height, pixels).context("The cropped window is incomplete")
}

pub(super) fn capture_window(
    window: &xcap::Window,
    options: &CaptureOptions,
    admission: &Admission,
    cancel: &crate::NativeCaptureCheck<'_>,
) -> Result<RgbaImage> {
    let _dpi = DpiScope::new()?;
    let check = || -> Result<()> {
        admission
            .verify(&window_proof(window)?)
            .map_err(anyhow::Error::from)
    };
    cancel()?;
    check()?;
    let Proof::Window {
        geometry: before,
        color,
        ..
    } = admission.proof()
    else {
        anyhow::bail!("Native window reservation type changed");
    };
    let before = *before;
    let mut image = if let Some(color) = color.selected {
        hdr::window(window, before.0, color, &check, cancel)?
    } else {
        window.capture_image()?
    };
    let full = before.0;
    ensure!(
        i64::from(full[2]) - i64::from(full[0]) == i64::from(image.width())
            && i64::from(full[3]) - i64::from(full[1]) == i64::from(image.height()),
        "Native window capture disagrees with physical frame bounds"
    );
    let mut origin = (full[0], full[1]);
    if options.window_frame == CaptureWindowFrame::Client {
        let client = before.1;
        ensure!(
            client[0] >= full[0]
                && client[1] >= full[1]
                && client[2] <= full[2]
                && client[3] <= full[3]
                && client[0] < client[2]
                && client[1] < client[3],
            "Native client bounds do not fit captured frame"
        );
        image = crop_in_place(
            image,
            crate::PixelRegion {
                x: (client[0] - full[0]) as u32,
                y: (client[1] - full[1]) as u32,
                width: (client[2] - client[0]) as u32,
                height: (client[3] - client[1]) as u32,
            },
        )?;
        origin = (client[0], client[1]);
    }
    options.flatten_window(&mut image);
    if options.cursor == CaptureCursor::Include {
        apply_cursor(&mut image, origin.0, origin.1)?;
    }
    check()?;
    ensure!(
        geometry(window)? == before,
        "Native window moved, resized or changed process during capture"
    );
    cancel()?;
    Ok(image)
}

pub(super) fn display_proof(
    monitor: &xcap::Monitor,
    area: Option<crate::PixelRegion>,
) -> Result<Proof> {
    let _dpi = DpiScope::new()?;
    Ok(Proof::Display {
        id: monitor.id()?,
        name: monitor.name()?,
        geometry: monitor_geometry(monitor)?,
        area,
        color: hdr::color(monitor)?,
    })
}
pub(super) fn window_proof(window: &xcap::Window) -> Result<Proof> {
    let _dpi = DpiScope::new()?;
    let geometry = geometry(window)?;
    Ok(Proof::Window {
        id: window.id()?,
        geometry,
        color: hdr::window_color(geometry.0)?,
    })
}
pub(super) fn prepare_display_admission(
    monitor: &xcap::Monitor,
    area: Option<crate::PixelRegion>,
) -> Result<Admission> {
    Admission::new(display_proof(monitor, area)?).map_err(anyhow::Error::from)
}
pub(super) fn prepare_window_admission(window: &xcap::Window) -> Result<Admission> {
    Admission::new(window_proof(window)?).map_err(anyhow::Error::from)
}
pub(super) fn capture_display(
    monitor: &xcap::Monitor,
    _: &CaptureOptions,
    admission: &Admission,
    cancel: &crate::NativeCaptureCheck<'_>,
) -> Result<RgbaImage> {
    capture_area(monitor, None, admission, cancel)
}
pub(super) fn capture_region(
    monitor: &xcap::Monitor,
    area: crate::PixelRegion,
    _: &CaptureOptions,
    admission: &Admission,
    cancel: &crate::NativeCaptureCheck<'_>,
) -> Result<RgbaImage> {
    capture_area(monitor, Some(area), admission, cancel)
}
fn capture_area(
    monitor: &xcap::Monitor,
    area: Option<crate::PixelRegion>,
    admission: &Admission,
    cancel: &crate::NativeCaptureCheck<'_>,
) -> Result<RgbaImage> {
    let check = || -> Result<()> {
        admission
            .verify(&display_proof(monitor, area)?)
            .map_err(anyhow::Error::from)
    };
    cancel()?;
    check()?;
    let Proof::Display {
        geometry, color, ..
    } = admission.proof()
    else {
        anyhow::bail!("Native display reservation type changed");
    };
    let area = area.unwrap_or(crate::PixelRegion {
        x: 0,
        y: 0,
        width: geometry.width,
        height: geometry.height,
    });
    // Route by the immutable admitted proof, never by a fresh live color query.
    let output = match color {
        Some(color) => hdr::display(monitor, area, *color, &check, cancel)?,
        None => monitor.capture_region(area.x, area.y, area.width, area.height)?,
    };
    check()?;
    cancel()?;
    Ok(output)
}

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn cropping_in_place_equals_a_copy_and_keeps_the_buffer() {
        let source = RgbaImage::from_fn(7, 5, |x, y| image::Rgba([x as u8, y as u8, 3, 4]));
        for [x, y, width, height] in [[0, 0, 7, 5], [1, 2, 5, 3], [0, 4, 7, 1], [6, 0, 1, 5]] {
            let image = source.clone();
            let address = image.as_ptr();
            let area = crate::PixelRegion {
                x,
                y,
                width,
                height,
            };
            let cropped = crop_in_place(image, area).unwrap();
            assert_eq!(cropped.as_ptr(), address);
            assert_eq!(
                cropped,
                image::imageops::crop_imm(&source, x, y, width, height).to_image()
            );
        }
        let outside = crate::PixelRegion {
            x: 3,
            y: 0,
            width: 5,
            height: 5,
        };
        assert!(crop_in_place(source, outside).is_err());
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    /// What Windows itself paints for this pointer on an area of one gray value.
    fn painted_by_windows(handle: HCURSOR, size: u32, background: u8) -> Result<RgbaImage> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // The bitmap owns `bits`, which are only used while it lives.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            ensure!(!dc.is_null() && !bitmap.is_null() && !bits.is_null());
            let previous = SelectObject(dc, bitmap);
            let pixels =
                std::slice::from_raw_parts_mut(bits.cast::<u8>(), (size * size * 4) as usize);
            pixels.fill(background);
            let drawn = DrawIconEx(dc, 0, 0, handle, 0, 0, 0, null_mut(), DI_NORMAL);
            GdiFlush();
            let mut bytes = pixels.to_vec();
            SelectObject(dc, previous);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ensure!(drawn != 0);
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
                pixel[3] = 255;
            }
            RgbaImage::from_raw(size, size, bytes).context("size")
        }
    }

    #[test]
    fn every_system_pointer_is_drawn_like_windows_draws_it() -> Result<()> {
        for name in [
            IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_WAIT, IDC_APPSTARTING, IDC_NO, IDC_CROSS,
            IDC_SIZEALL, IDC_HELP,
        ] {
            let handle = unsafe { LoadCursorW(null_mut(), name) };
            ensure!(!handle.is_null());
            let mut info = ICONINFO::default();
            ensure!(unsafe { GetIconInfo(handle, &mut info) } != 0);
            let _bitmaps = (Bitmap(info.hbmMask), Bitmap(info.hbmColor));
            let hotspot = [info.xHotspot as i32, info.yHotspot as i32];
            for background in [0, 90, 255] {
                let [r, g, b] = [background; 3];
                let mut image = RgbaImage::from_pixel(64, 64, image::Rgba([r, g, b, 255]));
                draw_cursor(&mut image, handle, hotspot, [0, 0])?;
                let expected = painted_by_windows(handle, 64, background)?;
                for (own, native) in image.as_raw().iter().zip(expected.as_raw()) {
                    assert!(own.abs_diff(*native) <= 2, "{own} instead of {native}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_missing_pointer_keeps_the_picture() {
        let mut image = RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        draw_cursor(&mut image, null_mut(), [0, 0], [0, 0]).unwrap();
        assert!(image.pixels().all(|pixel| pixel.0 == [1, 2, 3, 255]));
    }
}
