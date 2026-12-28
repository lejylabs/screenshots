//! Serves the icons embedded in the program.
use crate::ui::icon::EMBEDDED;
use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

pub(super) struct AppAssets;
impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(EMBEDDED.iter().find(|(name, _)| *name == path).map(|(_, icon)| Cow::Borrowed(*icon)))
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(EMBEDDED
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::new_static(name))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{DevicePixels, SvgRenderer, SvgSize, size};
    use std::sync::Arc;

    #[test]
    fn maintained_svg_renderer_draws_the_embedded_application_icons() {
        let renderer = SvgRenderer::new(Arc::new(AppAssets));
        let paths = AppAssets.list("icons/").unwrap();
        assert!(paths.len() >= 20);
        for path in paths {
            let svg = AppAssets.load(&path).unwrap().unwrap();
            let parsed = renderer.parse_svg(&svg).unwrap();
            let image = renderer
                .render_parsed(
                    &parsed,
                    SvgSize::ExactSize(size(DevicePixels(24), DevicePixels(24))),
                )
                .unwrap();
            assert_eq!(image.size(0), size(DevicePixels(24), DevicePixels(24)));
            assert!(
                image
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|p| p[3] != 0),
                "Embedded icon rendered empty: {path}"
            );
        }
    }

    /// An icon that is missing from the list above compiles, but shows nothing.
    #[test]
    fn every_icon_named_in_the_source_is_embedded() {
        fn names(folder: &std::path::Path, found: &mut std::collections::BTreeSet<String>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    names(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    for prefix in ["Glyph::", "IconName::"] {
                        found.extend(source.split(prefix).skip(1).map(|rest| {
                            rest.chars()
                                .take_while(char::is_ascii_alphanumeric)
                                .collect::<String>()
                        }));
                    }
                }
            }
        }
        let mut used = std::collections::BTreeSet::new();
        names(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut used,
        );
        let missing: Vec<_> = crate::ui::IconName::ALL
            .iter()
            .filter(|icon| used.contains(&format!("{icon:?}")))
            .filter(|icon| !matches!(AppAssets.load(icon.path()), Ok(Some(_))))
            .collect();
        assert!(used.contains("Bug"));
        assert!(missing.is_empty(), "Not embedded: {missing:?}");
    }

    struct TestFonts;
    impl AssetSource for TestFonts {
        fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
            let data: &'static [u8] = match path {
                "fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf" => {
                    include_bytes!("../../../vendor/cosmic-text/fonts/NotoSans-Regular.ttf")
                }
                "fonts/lilex/Lilex-Regular.ttf" => {
                    include_bytes!("../../../vendor/cosmic-text/fonts/NotoSansArabic.ttf")
                }
                _ => return Ok(None),
            };
            Ok(Some(Cow::Borrowed(data)))
        }
        fn list(&self, _: &str) -> anyhow::Result<Vec<SharedString>> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn maintained_svg_renderer_shapes_text_and_combining_marks_with_supplied_fonts() {
        let renderer = SvgRenderer::new(Arc::new(TestFonts));
        for text in ["Capture e\u{301}\u{302}\u{303}", "مرحبا", "Capture 😀 ✅"] {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" width="240" height="64"><text x="8" y="40" font-family="Noto Sans, Noto Sans Arabic" font-size="26">{text}</text></svg>"#
            );
            let parsed = renderer.parse_svg(svg.as_bytes()).unwrap();
            let image = renderer
                .render_parsed(&parsed, SvgSize::ScaleFactor(1.0))
                .unwrap();
            assert!(
                image
                    .as_bytes(0)
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|p| p[3] != 0)
                    .count()
                    > 40,
                "Text rendered empty: {text}"
            );
        }
    }
}
