//! Exact pixel regions for repeatable captures, with named presets.
use super::*;

impl CaptureWorkspace {
    pub(super) fn render_sources(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap_3()
            .child(self.back_to_images(cx))
            .child(self.render_exact_region(page, cx).w_full())
    }

    fn render_exact_region(&self, page: Page, cx: &mut Context<Self>) -> gpui::Div {
        let blocked = page.unavailable || self.refreshing;
        panel(cx)
            .child(section_title("Exact region"))
            .child(hint(
                cx,
                "Pixels from the top-left corner of the display. Save up to 16 presets.",
            ))
            .children(self.exact_region_inputs.iter().map(|inputs| {
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .children(inputs.iter().enumerate().map(|(index, input)| {
                        div()
                            .w(px(100.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_sm()
                            .child(tr(["X", "Y", "Width", "Height"][index]))
                            .child(
                                Input::new(input)
                                    .id(("exact-region-input", index))
                                    .aria_label(
                                        tr(["Region X", "Region Y", "Region width", "Region height"]
                                            [index]),
                                    )
                                    .disabled(blocked),
                            )
                    }))
                    .children(self.region_preset_name.iter().map(|input| {
                        div()
                            .flex_1()
                            .min_w(px(140.))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .text_sm()
                            .child(tr("Preset name"))
                            .child(
                                Input::new(input)
                                    .id("region-preset-name")
                                    .aria_label(tr("Region preset name"))
                                    .disabled(blocked),
                            )
                    }))
            }))
            .children(self.xcap_displays.iter().map(|display| {
                let (capture, save) = (display.clone(), display.clone());
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(120.))
                            .text_sm()
                            .text_ellipsis()
                            .child(display.name.clone()),
                    )
                    .child(
                        Button::new(gpui::SharedString::from(format!(
                            "exact-region-{}",
                            display.id
                        )))
                        .outline()
                        .small()
                        .label(tr("Capture"))
                        .accessibility_label(tr(format!("Capture exact region on {}", display.name)))
                        .disabled(blocked)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.capture_exact_region(capture.clone(), cx)
                        })),
                    )
                    .child(
                        Button::new(gpui::SharedString::from(format!(
                            "save-region-preset-{}",
                            display.id
                        )))
                        .ghost()
                        .small()
                        .label(tr("Save preset"))
                        .accessibility_label(tr(format!("Save region preset for {}", display.name)))
                        .disabled(blocked)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_region_preset(save.clone(), cx)
                        })),
                    )
            }))
            .children(
                self.region_presets
                    .iter()
                    .cloned()
                    .enumerate()
                    .map(|(index, preset)| {
                        let remove = preset.clone();
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .text_sm()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w(px(120.))
                                    .text_ellipsis()
                                    .child(tr(format!(
                                        "{} · {} × {} at {}, {}",
                                        preset.name,
                                        preset.width,
                                        preset.height,
                                        preset.x,
                                        preset.y
                                    ))),
                            )
                            .child(
                                Button::new(("use-region-preset", index))
                                    .outline()
                                    .small()
                                    .label(tr("Use"))
                                    .disabled(page.unavailable)
                                    .accessibility_label(tr(format!(
                                        "Use region preset {}",
                                        preset.name
                                    )))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.use_region_preset(&preset, window, cx)
                                    })),
                            )
                            .child(
                                Button::new(("remove-region-preset", index))
                                    .ghost()
                                    .small()
                                    .label(tr("Remove"))
                                    .disabled(page.unavailable)
                                    .accessibility_label(tr(format!(
                                        "Remove region preset {}",
                                        remove.name
                                    )))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_region_preset(&remove, cx)
                                    })),
                            )
                    }),
            )
            .when(!self.exact_region_status.is_empty(), |view| {
                view.child(div().text_sm().child(tr(self.exact_region_status.clone())))
            })
    }
}
