//! Parts of other programs' windows that a selection can snap to. Windows only.
use crate::WindowInfo;
use std::collections::HashMap;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
    UI::WindowsAndMessaging::{
        EnumChildWindows, EnumWindows, GA_PARENT, GWL_EXSTYLE, GetAncestor, GetClassNameW,
        GetCursorPos, GetLayeredWindowAttributes, GetWindowDisplayAffinity, GetWindowLongPtrW,
        GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindowVisible,
        LWA_ALPHA, SetCursorPos, WDA_EXCLUDEFROMCAPTURE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    },
};

const MAX_PER_WINDOW: usize = 512;
const MAX_TOTAL: usize = 2048;
/// Smaller parts are decoration and would make the outline jump.
const MIN_EDGE: i32 = 12;

type Edges = [i32; 4];

/// Everything on the desktop a selection can snap to, topmost first: windows, menus, the taskbar
/// and their controls. Cheap enough to run right before the capture, so outlines and frozen pixels
/// show the same moment. Sends no messages, so a program that hangs cannot delay it. `app_name`
/// stays empty because reading it opens the program's file.
pub fn window_outlines() -> Vec<WindowInfo> {
    let Ok(_dpi) = crate::capture_native::dpi_scope() else {
        return Vec::new();
    };
    let mut handles: Vec<HWND> = Vec::new();
    // The callback runs only during this call and gets the exclusive reference passed here.
    unsafe { EnumWindows(Some(collect), &raw mut handles as LPARAM) };
    with_window_controls(handles.into_iter().filter_map(outline).collect())
}

/// A top-level window that is in the picture and that a click would reach.
fn outline(window: HWND) -> Option<WindowInfo> {
    // Handles that were closed in the meantime make these calls fail, nothing more. Every output
    // pointer is a local of the size passed with it.
    unsafe {
        if IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
            return None;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        if passes_clicks(style) {
            return None;
        }
        let mut cloaked = 0_u32;
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        let mut affinity = 0;
        GetWindowDisplayAffinity(window, &mut affinity);
        if cloaked != 0 || affinity == WDA_EXCLUDEFROMCAPTURE {
            return None;
        }
        let (mut alpha, mut flags) = (0, 0);
        if style & WS_EX_LAYERED != 0
            && GetLayeredWindowAttributes(window, std::ptr::null_mut(), &mut alpha, &mut flags) != 0
            && flags & LWA_ALPHA != 0
            && alpha == 0
        {
            return None;
        }
        let mut class = [0_u16; 64];
        let length = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        // The desktop itself is offered as the whole display.
        if matches!(class.as_str(), "Progman" | "WorkerW") {
            return None;
        }
        // Without the invisible borders used for resizing.
        let mut rect = RECT::default();
        let framed = DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        ) == 0;
        if !framed && GetWindowRect(window, &mut rect) == 0 {
            return None;
        }
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return None;
        }
        let mut title = [0_u16; 512];
        let length = InternalGetWindowText(window, title.as_mut_ptr(), title.len() as i32);
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        Some(WindowInfo {
            id: (window as usize as u32).to_string(),
            pid,
            title: String::from_utf16_lossy(&title[..length.max(0) as usize]),
            app_name: String::new(),
            x: rect.left,
            y: rect.top,
            width: rect.right.abs_diff(rect.left),
            height: rect.bottom.abs_diff(rect.top),
            is_minimized: false,
        })
    }
}

/// Watermarks, screen filters and shadows lie over other windows without being meant by a click.
fn passes_clicks(style: u32) -> bool {
    let all = |bits| style & bits == bits;
    all(WS_EX_TRANSPARENT | WS_EX_LAYERED) || all(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
}

/// Puts the visible controls of every window in front of it, smallest first, so that the first
/// entry containing a point is the innermost one. The caller holds the DPI scope.
fn with_window_controls(windows: Vec<WindowInfo>) -> Vec<WindowInfo> {
    let mut left = MAX_TOTAL;
    let mut result = Vec::with_capacity(windows.len());
    for window in windows {
        if left > 0 {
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
    // `list` is the vector the caller passed to this enumeration.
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

    #[test]
    fn overlays_that_let_clicks_through_are_not_offered() {
        assert!(passes_clicks(WS_EX_TRANSPARENT | WS_EX_LAYERED));
        assert!(passes_clicks(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED));
        // Menus and the taskbar.
        assert!(!passes_clicks(WS_EX_TOOLWINDOW));
        assert!(!passes_clicks(WS_EX_LAYERED));
    }

    /// Opens nothing. Titles are left out of the output.
    #[test]
    #[ignore = "measures the desktop of whoever runs it"]
    fn outline_cost() {
        let mut fast = Vec::new();
        for _ in 0..200 {
            let start = std::time::Instant::now();
            std::hint::black_box(window_outlines());
            fast.push(start.elapsed());
        }
        fast.sort();
        let backend = crate::XcapBackend::new(std::env::temp_dir());
        let mut named = Vec::new();
        for _ in 0..20 {
            let start = std::time::Instant::now();
            std::hint::black_box(crate::CaptureBackend::list_windows(&backend).unwrap());
            named.push(start.elapsed());
        }
        named.sort();
        let outlines = window_outlines();
        let untitled = outlines.iter().filter(|w| w.title.is_empty()).count();
        println!(
            "outlines {} ({untitled} untitled): p50 {:?} p95 {:?} max {:?}",
            outlines.len(), fast[100], fast[190], fast[199]
        );
        println!("with program names: p50 {:?} max {:?}", named[10], named[19]);
        for w in outlines.iter().filter(|w| w.title.is_empty()) {
            println!("untitled {}x{} at {},{}", w.width, w.height, w.x, w.y);
        }
    }
}
