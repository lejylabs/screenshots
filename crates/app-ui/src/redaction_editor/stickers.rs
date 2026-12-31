//! Fonts for labels, and the pointer and emoji that can be placed on an image.
use super::*;
use crate::language::tr;
use crate::ui::{Command, CommandGroup, CommandItem, CommandState};
use gpui::SharedString;

/// Common in explanations; the first place in the row belongs to the mouse pointer.
pub(crate) const EMOJI: [&str; 24] = [
    "👍", "👎", "👆", "👇", "👈", "👉", "✅", "❌", "❗", "❓", "⭐", "❤️", "🔥", "🎉", "💡", "⚠️",
    "🚫", "🔒", "🐞", "🚀", "😀", "😂", "🤔", "😢",
];
/// Large enough to be enlarged a little; a picture of it takes about 100 KB.
const PICTURE_HEIGHT: u32 = 128;

/// The font chosen last, for the next image. `None` is the usual one.
struct LastFont(Option<SharedString>);
impl gpui::Global for LastFont {}

pub(super) fn last_font(cx: &App) -> Option<SharedString> {
    cx.try_global::<LastFont>().and_then(|font| font.0.clone())
}

pub(super) struct FontPicker {
    state: gpui::Entity<CommandState>,
    /// Read in the background each time the list opens; nothing is kept afterwards.
    pub(super) names: std::rc::Rc<[SharedString]>,
}

/// Names a person can choose: no hidden and no sideways variants.
fn font_choices(mut names: Vec<String>) -> Vec<SharedString> {
    names.retain(|name| !name.is_empty() && !name.starts_with(['.', '@']));
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    names.into_iter().map(SharedString::from).collect()
}

impl RedactionEditor {
    pub(super) fn toggle_font_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.color_picker = None;
        if self.close_font_picker(window, cx) {
            return;
        }
        let Some(fonts) = cx.try_global::<CaptionFonts>().map(|fonts| fonts.0.clone()) else {
            self.text_error = Some("Native text renderer is unavailable".into());
            cx.notify();
            return;
        };
        let state = cx.new(|cx| CommandState::new(window, cx));
        state.update(cx, |state, cx| state.focus(window, cx));
        self.font_picker = Some(FontPicker { state: state.clone(), names: Default::default() });
        cx.spawn_in(window, async move |this, cx| {
            let names =
                cx.background_spawn(async move { font_choices(fonts.all_font_names()) }).await;
            this.update(cx, |this, cx| {
                // Another list may have been opened meanwhile.
                if let Some(picker) = &mut this.font_picker
                    && picker.state == state
                {
                    picker.names = names.into();
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Whether there was one; the text being written gets the keyboard back.
    pub(super) fn close_font_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.font_picker.take().is_none() {
            return false;
        }
        let focus = match &self.text_draft {
            Some(draft) => draft.input.read(cx).focus.clone(),
            None => self.focus.clone(),
        };
        window.focus(&focus, cx);
        cx.notify();
        true
    }

    fn use_font(&mut self, font: Option<SharedString>, window: &mut Window, cx: &mut Context<Self>) {
        self.text_font = font.clone();
        cx.set_global(LastFont(font));
        self.close_font_picker(window, cx);
        cx.notify();
    }

    pub(super) fn render_font_picker(&self, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let picker = self.font_picker.as_ref()?;
        let names = picker.names.clone();
        let usual = CommandItem::new(tr("Standard font"), |_, _| tr("Standard font"));
        let installed = names.iter().map(|name| {
            let shown = name.clone();
            CommandItem::new(name.clone(), move |_, _| shown.clone())
        });
        let owner = cx.entity().downgrade();
        let list = Command::new(&picker.state)
            .placeholder(tr("Search fonts…"))
            .empty(tr("No font has this name"))
            .group(CommandGroup::new(tr("Font"), std::iter::once(usual).chain(installed).collect()))
            .on_confirm(move |index, window, cx| {
                let font = index.row.checked_sub(1).and_then(|row| names.get(row).cloned());
                owner.update(cx, |this, cx| this.use_font(font, window, cx)).ok();
            });
        Some(toolbar::pill(cx).w(px(280.)).child(div().w_full().child(list)))
    }

    /// Puts the chosen pointer or emoji where the image was clicked.
    pub(super) fn place_sticker(&mut self, at: [u32; 2], cx: &mut Context<Self>) {
        if self.picture_blocked() {
            return;
        }
        let emoji = self.sticker.checked_sub(1).map(|index| EMOJI[index % EMOJI.len()]);
        let fonts = cx.try_global::<CaptionFonts>().map(|fonts| fonts.0.clone());
        let cancel = self.effects_cancel.clone();
        let image = [self.source.width, self.source.height];
        let scale = self.source.display_geometry.map_or(1., |display| display.scale_factor.max(1.));
        self.picture_loading = true;
        self.text_error = None;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let cancelled = || cancel.load(std::sync::atomic::Ordering::Relaxed);
                    let pixels = match emoji {
                        None => app_core::pointer_picture(PICTURE_HEIGHT)
                            .map_err(|error| format!("{error:#}"))?,
                        Some(emoji) => {
                            let fonts = fonts.ok_or("Native text renderer is unavailable")?;
                            crate::caption::emoji_picture(fonts.as_ref(), emoji, PICTURE_HEIGHT)?
                        }
                    };
                    prepare_picture(Arc::new(pixels), image, cancelled)
                })
                .await;
            this.update(cx, |this, cx| {
                let height = if emoji.is_some() { 48. } else { 32. } * scale;
                let area = result.as_ref().ok().map(|asset| {
                    let (width, natural) = asset.pixels.dimensions();
                    sticker_area(at, [width, natural], height, emoji.is_none(), image)
                });
                this.place_picture(result, area, cx)
            })
            .ok();
        })
        .detach();
        cx.notify();
    }
}

/// A pointer has its tip at `at`, everything else its center; it stays inside the image.
fn sticker_area(
    at: [u32; 2],
    size: [u32; 2],
    height: f32,
    pointer: bool,
    image: [u32; 2],
) -> PixelRegion {
    let zoom = (height / size[1] as f32)
        .min(image[0] as f32 / size[0] as f32)
        .min(image[1] as f32 / size[1] as f32);
    let shown: [u32; 2] = std::array::from_fn(|axis| {
        ((size[axis] as f32 * zoom).round() as u32).clamp(1, image[axis])
    });
    let origin: [u32; 2] = std::array::from_fn(|axis| {
        let point = if pointer {
            (app_core::POINTER_TIP * shown[1] as f32).round() as u32
        } else {
            shown[axis] / 2
        };
        at[axis].saturating_sub(point).min(image[axis] - shown[axis])
    });
    PixelRegion { x: origin[0], y: origin[1], width: shown[0], height: shown[1] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stickers_point_or_center_and_stay_inside() {
        let image = [200, 100];
        let place = |at, pointer| {
            let area = sticker_area(at, [65, 100], 20., pointer, image);
            [area.x, area.y, area.width, area.height]
        };
        assert_eq!(place([50, 50], true), [49, 49, 13, 20]);
        assert_eq!(place([50, 50], false), [44, 40, 13, 20]);
        assert_eq!(place([199, 99], true), [187, 80, 13, 20]);
        let small = sticker_area([1, 1], [65, 100], 48., false, [10, 10]);
        assert_eq!([small.x, small.y, small.width, small.height], [0, 0, 7, 10]);
    }

    #[test]
    fn font_choices_are_sorted_once_and_without_hidden_ones() {
        let names = ["Verdana", ".Hidden", "@Gulim", "arial", "Verdana", ""];
        let shown = font_choices(names.map(String::from).to_vec());
        assert_eq!(shown, ["arial", "Verdana"]);
    }
}
