use super::Entry;
use gpui::{Action, App, Pixels, Point, Window};
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained,
    runtime::NSObject, sel,
};
use objc2_app_kit::{NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSPoint, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::Cell;

define_class!(
    // SAFETY: NSObject has no requirements for subclasses, and this one does not
    // implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ScreenshotsEditMenuTarget"]
    #[ivars = Cell<isize>]
    struct Target;

    impl Target {
        #[unsafe(method(chosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            self.ivars().set(item.tag());
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(Cell::new(-1));
        // SAFETY: `init` of NSObject takes nothing and returns the object.
        unsafe { msg_send![super(this), init] }
    }
}

pub(super) fn show(
    entries: Vec<Entry>,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let Ok(RawWindowHandle::AppKit(handle)) =
        HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
    else {
        return;
    };
    // SAFETY: GPUI hands out its own live view, and this runs on the main thread.
    let Some(view) = (unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<NSView>()) })
    else {
        return;
    };
    let window = Window::window_handle(window);
    // The menu runs its own event loop. In a task GPUI is not borrowed meanwhile,
    // so the window keeps drawing.
    cx.spawn(async move |cx| {
        let action = run(&view, &entries, position);
        window
            .update(cx, |_, window, cx| {
                if let Some(action) = action {
                    window.dispatch_action(action, cx);
                }
                // The menu swallowed the pointer events of its time.
                window.refresh();
            })
            .ok();
    })
    .detach();
}

fn run(view: &NSView, entries: &[Entry], position: Point<Pixels>) -> Option<Box<dyn Action>> {
    let mtm = MainThreadMarker::new()?;
    let target = Target::new(mtm);
    let menu = NSMenu::new(mtm);
    menu.setAutoenablesItems(false);
    for (ix, entry) in entries.iter().enumerate() {
        let Some(entry) = entry else {
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            continue;
        };
        let item = NSMenuItem::new(mtm);
        item.setTitle(&NSString::from_str(&entry.label));
        item.setEnabled(entry.enabled);
        item.setTag(ix as isize);
        // SAFETY: `chosen:` takes the item that sends it, and the target outlives the
        // menu, which holds it only weakly.
        unsafe {
            item.setTarget(Some(&target));
            item.setAction(Some(sel!(chosen:)));
        }
        menu.addItem(&item);
    }
    // AppKit counts from the bottom.
    let at = NSPoint::new(
        f64::from(f32::from(position.x)),
        view.bounds().size.height - f64::from(f32::from(position.y)),
    );
    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(view));
    let ix = usize::try_from(target.ivars().get()).ok()?;
    entries.get(ix)?.as_ref().map(|item| item.action.boxed_clone())
}
