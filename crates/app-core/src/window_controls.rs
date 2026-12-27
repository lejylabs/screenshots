//! Parts of other programs' windows that a selection can snap to. Windows only.
use crate::WindowInfo;
use std::collections::HashMap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    UI::WindowsAndMessaging::{
        EnumChildWindows, GA_PARENT, GetAncestor, GetCursorPos, GetWindowRect, IsWindowVisible,
        SetCursorPos,
    },
};

const MAX_PER_WINDOW: usize = 512;
const MAX_TOTAL: usize = 2048;
/// Smaller parts are decoration and would make the outline jump.
const MIN_EDGE: i32 = 12;

type Edges = [i32; 4];

/// Puts the visible controls of every window in front of it, smallest first, so that the first
/// entry containing a point is the innermost one. Reads geometry only and sends no messages, so a
/// program that hangs cannot delay it.
pub fn with_window_controls(windows: Vec<WindowInfo>) -> Vec<WindowInfo> {
    let Ok(_dpi) = crate::capture_native::dpi_scope() else {
        return windows;
    };
    let mut left = MAX_TOTAL;
    let mut result = Vec::with_capacity(windows.len());
    for window in windows {
        if left > 0 && !window.is_minimized && !window.title.trim().is_empty() {
            let controls = controls(&window, left.min(MAX_PER_WINDOW));
            left -= controls.len();
            result.extend(controls.into_iter().map(|edges| WindowInfo {
                x: edges[0],
                y: edges[1],
                width: (edges[2] - edges[0]) as u32,
                height: (edges[3] - edges[1]) as u32,
                ..window.clone()
            }));
        }
        result.push(window);
    }
    result
}

fn controls(window: &WindowInfo, limit: usize) -> Vec<Edges> {
    let Ok(id) = window.id.parse::<u32>() else {
        return Vec::new();
    };
    let whole = [
        window.x,
        window.y,
        window.x.saturating_add_unsigned(window.width),
        window.y.saturating_add_unsigned(window.height),
    ];
    let root = id as usize as HWND;
    let mut children: Vec<HWND> = Vec::new();
    // The callback runs only during this call and gets the exclusive reference passed here.
    unsafe { EnumChildWindows(root, Some(collect), &raw mut children as LPARAM) };
    // Parents are listed before their children, so what a parent cuts off is known in time.
    let mut shown = HashMap::from([(root as usize, whole)]);
    let mut found = Vec::new();
    for child in children {
        let mut rect = RECT::default();
        // Handles that were closed in the meantime make these calls fail, nothing more.
        let parent = unsafe {
            if IsWindowVisible(child) == 0 || GetWindowRect(child, &mut rect) == 0 {
                continue;
            }
            GetAncestor(child, GA_PARENT)
        };
        let Some(outer) = shown.get(&(parent as usize)) else {
            continue;
        };
        let Some(edges) = overlap([rect.left, rect.top, rect.right, rect.bottom], *outer) else {
            continue;
        };
        shown.insert(child as usize, edges);
        found.push(edges);
    }
    worth_picking(found, whole, limit)
}

fn overlap(a: Edges, b: Edges) -> Option<Edges> {
    let both = [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ];
    (both[0] < both[2] && both[1] < both[3]).then_some(both)
}

fn worth_picking(mut found: Vec<Edges>, whole: Edges, limit: usize) -> Vec<Edges> {
    let area = |edges: &Edges| {
        (i64::from(edges[2]) - i64::from(edges[0])) * (i64::from(edges[3]) - i64::from(edges[1]))
    };
    found.retain(|edges| {
        *edges != whole && edges[2] - edges[0] >= MIN_EDGE && edges[3] - edges[1] >= MIN_EDGE
    });
    found.sort_by_key(|edges| (area(edges), *edges));
    found.dedup();
    found.truncate(limit);
    found
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> i32 {
    // `list` is the vector `controls` passed to this enumeration.
    let list = unsafe { &mut *(list as *mut Vec<HWND>) };
    list.push(window);
    i32::from(list.len() < MAX_TOTAL)
}

/// Moves the mouse pointer by physical pixels, for steps a hand cannot make.
pub fn move_pointer(x: i32, y: i32) {
    let Ok(_dpi) = crate::capture_native::dpi_scope() else {
        return;
    };
    let mut at = POINT::default();
    // Both calls only use this local point; without access to the desktop they do nothing.
    unsafe {
        if GetCursorPos(&mut at) != 0 {
            SetCursorPos(at.x.saturating_add(x), at.y.saturating_add(y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_are_clipped_smallest_first_and_without_noise() {
        let whole = [0, 0, 100, 80];
        assert_eq!(overlap([-5, 10, 50, 90], whole), Some([0, 10, 50, 80]));
        assert_eq!(overlap([100, 0, 120, 10], whole), None);
        let found = vec![
            whole,
            [0, 10, 100, 80],
            [10, 20, 40, 40],
            [10, 20, 40, 40],
            [0, 0, 100, 5],
        ];
        assert_eq!(
            worth_picking(found.clone(), whole, 9),
            [[10, 20, 40, 40], [0, 10, 100, 80]]
        );
        assert_eq!(worth_picking(found, whole, 1), [[10, 20, 40, 40]]);
    }
}
