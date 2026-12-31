//! Reads one area of the Windows desktop repeatedly, for scrolling captures and recordings.
//! Everything here belongs to the calling worker thread and ends with it.

use crate::scroll_join::{ScrollArea, ScrollEnd, scroll_through};
use anyhow::{Context, Result, ensure};
use image::RgbaImage;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::*,
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            SetThreadDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
            KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
            VK_DOWN, VK_ESCAPE, VK_NEXT,
        },
        WindowsAndMessaging::*,
    },
};

/// Physical desktop pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ScreenArea {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Makes this thread count in physical pixels and restores it afterwards.
pub(crate) struct PhysicalPixels(DPI_AWARENESS_CONTEXT);

impl PhysicalPixels {
    pub(crate) fn enter() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

/// One reusable picture; no memory is allocated per frame.
pub(crate) struct Grabber {
    area: ScreenArea,
    screen: HDC,
    memory: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    bits: *mut u8,
}

impl Grabber {
    pub(crate) fn new(area: ScreenArea) -> Result<Self> {
        crate::validate_image_size(area.width, area.height)?;
        unsafe {
            let mut grabber = Self {
                area,
                screen: GetDC(std::ptr::null_mut()),
                memory: std::ptr::null_mut(),
                bitmap: std::ptr::null_mut(),
                previous: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
            };
            ensure!(!grabber.screen.is_null(), "The screen cannot be read");
            grabber.memory = CreateCompatibleDC(grabber.screen);
            ensure!(!grabber.memory.is_null(), "The screen cannot be read");
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: area.width as i32,
                // Negative: the first row is the top one.
                biHeight: -(area.height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..info.bmiHeader
            };
            let mut bits = std::ptr::null_mut();
            grabber.bitmap = CreateDIBSection(
                grabber.memory,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            ensure!(
                !grabber.bitmap.is_null() && !bits.is_null(),
                "Not enough memory for the picture"
            );
            grabber.bits = bits.cast();
            grabber.previous = SelectObject(grabber.memory, grabber.bitmap);
            Ok(grabber)
        }
    }

    /// Blue, green, red and an unused byte per pixel, top row first. The next call replaces
    /// all of it, so callers may draw into it.
    pub(crate) fn grab(&mut self, pointer: bool) -> Result<&mut [u8]> {
        unsafe {
            ensure!(
                BitBlt(
                    self.memory,
                    0,
                    0,
                    self.area.width as i32,
                    self.area.height as i32,
                    self.screen,
                    self.area.x,
                    self.area.y,
                    SRCCOPY,
                ) != 0,
                "The screen cannot be read right now"
            );
            if pointer {
                self.draw_pointer();
            }
            GdiFlush();
            Ok(std::slice::from_raw_parts_mut(
                self.bits,
                self.area.width as usize * self.area.height as usize * 4,
            ))
        }
    }

    unsafe fn draw_pointer(&self) {
        unsafe {
            let mut cursor: CURSORINFO = std::mem::zeroed();
            cursor.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut cursor) == 0 || cursor.flags != CURSOR_SHOWING {
                return;
            }
            let mut icon: ICONINFO = std::mem::zeroed();
            if GetIconInfo(cursor.hCursor, &mut icon) == 0 {
                return;
            }
            DrawIconEx(
                self.memory,
                cursor.ptScreenPos.x - self.area.x - icon.xHotspot as i32,
                cursor.ptScreenPos.y - self.area.y - icon.yHotspot as i32,
                cursor.hCursor,
                0,
                0,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
            for bitmap in [icon.hbmMask, icon.hbmColor] {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
            }
        }
    }

    fn picture(&mut self) -> Result<RgbaImage> {
        let (width, height) = (self.area.width, self.area.height);
        let mut pixels = self.grab(false)?.to_vec();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        RgbaImage::from_raw(width, height, pixels).context("The picture is incomplete")
    }
}

impl Drop for Grabber {
    fn drop(&mut self) {
        unsafe {
            if !self.previous.is_null() {
                SelectObject(self.memory, self.previous);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.memory.is_null() {
                DeleteDC(self.memory);
            }
            if !self.screen.is_null() {
                ReleaseDC(std::ptr::null_mut(), self.screen);
            }
        }
    }
}

/// Not every window listens to the wheel. Later ways are only tried while nothing has moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScrollWay {
    Wheel,
    /// What a click on the scrollbar arrow sends.
    Message,
    Arrow,
    Page,
}

impl ScrollWay {
    fn next(self) -> Option<Self> {
        match self {
            Self::Wheel => Some(Self::Message),
            Self::Message => Some(Self::Arrow),
            Self::Arrow => Some(Self::Page),
            Self::Page => None,
        }
    }
}

struct Desktop<'a> {
    way: ScrollWay,
    window: HWND,
    grabber: Grabber,
    center: POINT,
    started: Instant,
    canceled: &'a dyn Fn() -> bool,
}

impl ScrollArea for Desktop<'_> {
    fn settled(&mut self) -> Result<RgbaImage> {
        // Many windows scroll smoothly; wait until two pictures are the same.
        let limit = Instant::now() + Duration::from_millis(1500);
        std::thread::sleep(Duration::from_millis(120));
        let mut last = self.grabber.picture()?;
        while Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(50));
            let next = self.grabber.picture()?;
            if next == last {
                break;
            }
            last = next;
        }
        Ok(last)
    }

    fn scroll(&mut self, notches: u32) -> Result<()> {
        match self.way {
            ScrollWay::Wheel => self.turn_wheel(notches),
            ScrollWay::Message => {
                let target = unsafe { WindowFromPoint(self.center) };
                for _ in 0..notches * 3 {
                    ensure!(
                        unsafe { PostMessageW(target, WM_VSCROLL, SB_LINEDOWN as usize, 0) } != 0,
                        "Windows did not allow scrolling this window"
                    );
                }
                Ok(())
            }
            ScrollWay::Arrow => self.press(VK_DOWN, notches * 3),
            ScrollWay::Page => self.press(VK_NEXT, 1),
        }
    }

    fn try_another_way(&mut self) -> bool {
        self.way.next().map(|way| self.way = way).is_some()
    }

    fn stopped(&mut self) -> Result<bool> {
        ensure!(
            !(self.canceled)() && unsafe { GetAsyncKeyState(VK_ESCAPE.into()) } == 0,
            "Canceled"
        );
        Ok(moved(self.center) || self.started.elapsed() > Duration::from_secs(120))
    }
}

impl Desktop<'_> {
    /// Keys go to the active window, so it must still be the chosen one.
    fn press(&self, key: u16, times: u32) -> Result<()> {
        for _ in 0..times {
            ensure!(
                unsafe { GetForegroundWindow() } == self.window,
                "Another window became active"
            );
            let input = [0, KEYEVENTF_KEYUP].map(|up| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: key,
                        wScan: 0,
                        dwFlags: KEYEVENTF_EXTENDEDKEY | up,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            ensure!(
                unsafe { SendInput(2, input.as_ptr(), std::mem::size_of::<INPUT>() as i32) } == 2,
                "Windows did not allow scrolling this window"
            );
        }
        Ok(())
    }

    fn turn_wheel(&self, notches: u32) -> Result<()> {
        // Single notches, because some windows ignore the size of a larger step.
        for _ in 0..notches {
            let input = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dx: 0,
                        dy: 0,
                        mouseData: (-(WHEEL_DELTA as i32)) as u32,
                        dwFlags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            };
            ensure!(
                unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) } == 1,
                "Windows did not allow scrolling this window"
            );
        }
        Ok(())
    }
}

/// The user took the mouse back.
fn moved(from: POINT) -> bool {
    let mut now = POINT { x: 0, y: 0 };
    let known = unsafe { GetCursorPos(&mut now) } != 0;
    known && ((now.x - from.x).abs() > 12 || (now.y - from.y).abs() > 12)
}

/// Scrolls the window under the area until its end and joins the pictures.
/// Moving the mouse stops early and keeps the result; Esc discards it.
pub fn capture_scrolling_area(
    area: ScreenArea,
    canceled: &dyn Fn() -> bool,
) -> Result<(RgbaImage, ScrollEnd)> {
    let _pixels = PhysicalPixels::enter();
    let grabber = Grabber::new(area)?;
    let center = POINT {
        x: area.x + area.width as i32 / 2,
        y: area.y + area.height as i32 / 2,
    };
    let mut before = POINT { x: 0, y: 0 };
    let window = unsafe {
        let window = GetAncestor(WindowFromPoint(center), GA_ROOT);
        ensure!(!window.is_null(), "There is no window in this area");
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        ensure!(
            process != std::process::id(),
            "Choose an area in another app's window"
        );
        SetForegroundWindow(window);
        GetCursorPos(&mut before);
        ensure!(
            SetCursorPos(center.x, center.y) != 0,
            "The mouse could not be moved to the area"
        );
        // Forget an Esc from before this capture.
        GetAsyncKeyState(VK_ESCAPE.into());
        window
    };
    let result = scroll_through(&mut Desktop {
        way: ScrollWay::Wheel,
        window,
        grabber,
        center,
        started: Instant::now(),
        canceled,
    });
    if !moved(center) {
        unsafe { SetCursorPos(before.x, before.y) };
    }
    result
}
