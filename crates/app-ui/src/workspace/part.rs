//! Parts of the window that are drawn again only when they or the app changed. Pointing at a
//! card then costs nothing in the left column.
use super::*;
use gpui::Entity;

type Draw = fn(&CaptureWorkspace, &Window, &mut Context<CaptureWorkspace>) -> gpui::AnyElement;

pub(crate) struct Part {
    owner: gpui::WeakEntity<CaptureWorkspace>,
    draw: Draw,
    #[cfg(test)]
    pub(crate) drawn: usize,
}

impl Render for Part {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.drawn += 1;
        }
        let draw = self.draw;
        self.owner
            .update(cx, |app, cx| draw(app, window, cx))
            .unwrap_or_else(|_| gpui::Empty.into_any_element())
    }
}

/// The parts of one window; made with its first frame.
pub(crate) struct Parts {
    pub(crate) nav: Entity<Part>,
    pub(crate) tiles: Entity<Part>,
    pub(crate) page: Entity<Part>,
}

impl Parts {
    pub(super) fn new(cx: &mut Context<CaptureWorkspace>) -> Self {
        let owner = cx.entity();
        let mut part = |draw: Draw| {
            cx.new(|cx| {
                cx.observe(&owner, |_, _, cx| cx.notify()).detach();
                Part {
                    owner: owner.downgrade(),
                    draw,
                    #[cfg(test)]
                    drawn: 0,
                }
            })
        };
        Self {
            nav: part(|app, _, cx| app.render_nav(cx).into_any_element()),
            tiles: part(|app, _, cx| app.render_tiles(cx).into_any_element()),
            page: part(|app, window, cx| app.render_page(window, cx)),
        }
    }
}

/// Reuses what was drawn, except for screen readers: they get their entries only while drawing.
pub(super) fn show(
    part: &Entity<Part>,
    size: gpui::StyleRefinement,
    window: &Window,
) -> gpui::AnyElement {
    if window.is_a11y_active() {
        div().map(|mut view| {
            *view.style() = size;
            view.child(part.clone())
        })
        .into_any_element()
    } else {
        part.clone().cached(size).into_any_element()
    }
}
