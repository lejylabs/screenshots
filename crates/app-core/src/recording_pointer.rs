//! Marks the mouse pointer and its clicks in a recording. Looks at the mouse only once per
//! picture of a running recording that asked for it.
use crate::screen_area::ScreenArea;
use std::time::{Duration, Instant};
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON},
    WindowsAndMessaging::*,
};

/// A short click stays visible this long.
const CLICK: Duration = Duration::from_millis(250);

pub(crate) struct Pointer {
    radius: i32,
    clicked: Option<Instant>,
}

/// What is drawn; the center counts from the area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    x: i32,
    y: i32,
    radius: i32,
    pressed: bool,
}

/// Part of the picture a mark covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

impl Pointer {
    pub(crate) fn new() -> Self {
        // Grows with the pointer size of the system.
        let pointer = unsafe { GetSystemMetrics(SM_CXCURSOR) }.clamp(32, 128);
        // Clicks from before belong to nothing in this recording.
        pressed();
        Self {
            radius: pointer * 3 / 4,
            clicked: None,
        }
    }

    /// Side of the largest part.
    pub(crate) fn side(&self) -> u32 {
        self.radius as u32 * 2 + 1
    }

    /// The mark for this moment; none while the pointer is hidden or outside.
    pub(crate) fn look(&mut self, area: ScreenArea) -> Option<Mark> {
        let now = Instant::now();
        if pressed() {
            self.clicked = Some(now);
        }
        let mut cursor: CURSORINFO = unsafe { std::mem::zeroed() };
        cursor.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
        // SAFETY: a valid structure with its size.
        if unsafe { GetCursorInfo(&mut cursor) } == 0 || cursor.flags != CURSOR_SHOWING {
            return None;
        }
        let mark = Mark {
            x: cursor.ptScreenPos.x - area.x,
            y: cursor.ptScreenPos.y - area.y,
            radius: self.radius,
            pressed: self.clicked.is_some_and(|at| now - at < CLICK),
        };
        mark.part((area.width as usize, area.height as usize))
            .map(|_| mark)
    }
}

/// Whether a button is down or was since the last call.
fn pressed() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .map(|button| unsafe { GetAsyncKeyState(button.into()) } != 0)
        .contains(&true)
}

impl Mark {
    #[cfg(test)]
    pub(crate) fn at(x: i32, y: i32) -> Self {
        Self {
            x,
            y,
            radius: 24,
            pressed: false,
        }
    }

    pub(crate) fn part(&self, (width, height): (usize, usize)) -> Option<Part> {
        let range = |center: i32, limit: usize| {
            let start = (center - self.radius).max(0) as usize;
            let end = usize::try_from(center + self.radius + 1).ok()?.min(limit);
            (start < end).then(|| (start, end - start))
        };
        let ((left, width), (top, height)) = (range(self.x, width)?, range(self.y, height)?);
        Some(Part {
            left,
            top,
            width,
            height,
        })
    }

    /// Draws into pixels of blue, green, red and an unused byte. The first one is at `origin`
    /// of the picture, and a row has `width` of them.
    pub(crate) fn paint(&self, pixels: &mut [u8], width: usize, origin: (usize, usize)) {
        let height = pixels.len() / (width * 4);
        let Some(part) = self.part((origin.0 + width, origin.1 + height)) else {
            return;
        };
        let color = if self.pressed {
            [40., 40., 235.]
        } else {
            [0., 200., 255.]
        };
        let radius = self.radius as f32;
        for y in part.top.max(origin.1)..part.top + part.height {
            for x in part.left.max(origin.0)..part.left + part.width {
                let distance = (x as f32 - self.x as f32).hypot(y as f32 - self.y as f32);
                // One pixel of soft edge outside, a strong ring, and a light disc in it.
                let inside = (radius - distance).clamp(0., 1.);
                let ring = (distance - radius + 4.).clamp(0., 1.);
                let alpha = inside * (0.3 + 0.55 * ring);
                let at = ((y - origin.1) * width + x - origin.0) * 4;
                for (value, color) in pixels[at..at + 3].iter_mut().zip(color) {
                    *value = (f32::from(*value) * (1. - alpha) + color * alpha) as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_drawn_the_same_whole_or_in_part_and_stays_inside() {
        let mark = Mark {
            x: 5,
            y: 30,
            radius: 12,
            pressed: false,
        };
        let size = (60, 40);
        let part = mark.part(size).unwrap();
        assert_eq!(
            part,
            Part {
                left: 0,
                top: 18,
                width: 18,
                height: 22
            }
        );
        let mut whole = vec![100u8; size.0 * size.1 * 4];
        mark.paint(&mut whole, size.0, (0, 0));
        let mut small = vec![100u8; part.width * part.height * 4];
        mark.paint(&mut small, part.width, (part.left, part.top));
        for y in 0..part.height {
            let row = ((part.top + y) * size.0 + part.left) * 4;
            assert_eq!(
                whole[row..][..part.width * 4],
                small[y * part.width * 4..][..part.width * 4]
            );
        }
        // Yellow in the middle, nothing next to it, and a click looks different.
        let center = (30 * size.0 + 5) * 4;
        assert!(whole[center] < 100 && whole[center + 2] > 100);
        assert_eq!(whole[(5 * size.0 + 40) * 4..][..4], [100; 4]);
        let mut clicked = vec![100u8; size.0 * size.1 * 4];
        Mark {
            pressed: true,
            ..mark
        }
        .paint(&mut clicked, size.0, (0, 0));
        assert!(clicked[center + 1] < whole[center + 1]);
        assert!(Mark { x: -20, ..mark }.part(size).is_none());
        assert!(Mark { y: 60, ..mark }.part(size).is_none());
    }
}
