//! Areas that scroll and show a scroll bar.
//!
//! Adapted from GPUI Component 1.1.0 (Apache-2.0, see THIRD_PARTY_NOTICES.md).
use gpui::{
    AnyElement, App, Div, Element, ElementId, InteractiveElement, Interactivity, IntoElement,
    Overflow, ParentElement, PointRefinement, RenderOnce, ScrollHandle, Stateful,
    StatefulInteractiveElement as _, StyleRefinement, Styled, Window, div,
};
use gpui_base::{
    InteractiveElementExt as _, ScrollBounce, Scrollbar, ScrollbarAxis, ScrollbarHandle,
    StyledExt as _,
};
use std::panic::Location;

/// A scroll bar for an area that keeps its own scroll handle. The area is its parent.
pub(super) fn scrollbar<H: ScrollbarHandle + Clone>(
    id: impl Into<ElementId>,
    handle: &H,
) -> impl IntoElement {
    div().absolute().inset_0().child(
        Scrollbar::new(handle)
            .id(id)
            .axis(ScrollbarAxis::Vertical)
            .viewport_from_layout(),
    )
}

pub trait ScrollableElement: InteractiveElement + Styled + ParentElement + Element {
    /// Scrolls this element up and down once it is higher than its place.
    #[track_caller]
    fn overflow_y_scrollbar(self) -> Scrollable<Self> {
        Scrollable {
            id: ElementId::CodeLocation(*Location::caller()),
            element: self,
        }
    }

    /// Shows a scroll bar over this element for a scrolling area inside it.
    #[track_caller]
    fn vertical_scrollbar<H: ScrollbarHandle + Clone>(self, handle: &H) -> Self {
        let id = ElementId::CodeLocation(*Location::caller());
        self.child(scrollbar(id, handle))
    }
}

impl ScrollableElement for Div {}
impl<E> ScrollableElement for Stateful<E>
where
    E: ParentElement + Styled + Element,
    Self: InteractiveElement,
{
}
#[cfg(test)]
impl<E> ScrollableElement for gpui_base::test_support::Observed<E> where
    E: ScrollableElement + Element<PrepaintState = Option<gpui::Hitbox>>
{
}

#[derive(IntoElement)]
pub struct Scrollable<E: ScrollableElement> {
    id: ElementId,
    element: E,
}

impl<E: ScrollableElement> Styled for Scrollable<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.element.style()
    }
}

impl<E: ScrollableElement> ParentElement for Scrollable<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.element.extend(elements)
    }
}

impl<E: ScrollableElement> InteractiveElement for Scrollable<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.element.interactivity()
    }
}

impl<E: ScrollableElement + 'static> RenderOnce for Scrollable<E> {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let handle = window
            .use_keyed_state(self.id.clone(), cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();
        // The frame takes the place the element asked for; the element itself grows.
        let style = self.element.style();
        let place = StyleRefinement {
            size: style.size.clone(),
            min_size: style.min_size.clone(),
            max_size: style.max_size.clone(),
            flex_grow: style.flex_grow,
            flex_shrink: style.flex_shrink,
            flex_basis: style.flex_basis,
            align_self: style.align_self,
            overflow: PointRefinement {
                x: None,
                y: Some(Overflow::Hidden),
            },
            ..Default::default()
        };
        let mut content = self
            .element
            .id((self.id.clone(), "content"))
            .flex_none()
            .h_auto()
            .min_h_full();
        content.style().max_size.height = None;
        let area = div()
            .id((self.id.clone(), "area"))
            .size_full()
            .flex()
            .flex_col()
            .track_scroll(&handle)
            .overflow_y_scroll()
            .lock_scroll_axis()
            .child(content);
        div()
            .id(self.id.clone())
            .size_full()
            .refine_style(&place)
            .relative()
            .flex()
            .flex_col()
            .child(ScrollBounce::new((self.id.clone(), "bounce"), &handle, area))
            .child(scrollbar((self.id, "scrollbar"), &handle))
    }
}
