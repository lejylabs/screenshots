//! Text recognition built into Windows. No installation, no process, no network and no files.
use anyhow::{Context, Result, ensure};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::HSTRING,
};

/// Four times an 8K frame would be excessive; one 8K display still fits.
const MAX_RGBA_BYTES: u64 = 160 * 1024 * 1024;
const MIN_TEXT_SIDE: u32 = 1200;

/// Installed languages as tag and display name, for example `de-DE` and `Deutsch (Deutschland)`.
pub(crate) fn languages() -> Result<Vec<(String, String)>> {
    let mut found = Vec::new();
    for language in OcrEngine::AvailableRecognizerLanguages()? {
        found.push((
            language.LanguageTag()?.to_string_lossy(),
            language.NativeName()?.to_string_lossy(),
        ));
    }
    Ok(found)
}

fn engine(tag: &str) -> Result<OcrEngine> {
    if tag.is_empty() {
        return OcrEngine::TryCreateFromUserProfileLanguages().context(
            "Windows has no text recognition for your languages. Add a language with text recognition in Windows Settings.",
        );
    }
    OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(tag))?)
        .with_context(|| format!("Windows text recognition for {tag} is not installed"))
}

/// The recognizer's own format from the start: a converted bitmap would be a second full copy
/// for as long as the recognition runs.
fn recognizer_bitmap(mut pixels: image::RgbaImage) -> Result<SoftwareBitmap> {
    let (width, height) = (
        i32::try_from(pixels.width())?,
        i32::try_from(pixels.height())?,
    );
    for pixel in pixels.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        let premultiplied = |value: u8| ((u32::from(value) * u32::from(a) + 127) / 255) as u8;
        pixel.0 = [premultiplied(b), premultiplied(g), premultiplied(r), a];
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(pixels.as_raw())?;
    drop(pixels);
    Ok(SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &writer.DetachBuffer()?,
        BitmapPixelFormat::Bgra8,
        width,
        height,
        BitmapAlphaMode::Premultiplied,
    )?)
}

pub(crate) fn recognize(pixels: image::RgbaImage, tag: &str) -> Result<String> {
    ensure!(
        u64::from(pixels.width()) * u64::from(pixels.height()) * 4 <= MAX_RGBA_BYTES,
        "The image is too large for text recognition"
    );
    let engine = engine(tag)?;
    let limit = OcrEngine::MaxImageDimension()?;
    ensure!(
        pixels.width() <= limit && pixels.height() <= limit,
        "Text recognition accepts at most {limit} pixels per side"
    );
    // Small screen text is recognized far better at twice the size.
    let pixels = if pixels.width().max(pixels.height()) < MIN_TEXT_SIDE {
        let (width, height) = (pixels.width() * 2, pixels.height() * 2);
        image::imageops::resize(
            &pixels,
            width,
            height,
            image::imageops::FilterType::CatmullRom,
        )
    } else {
        pixels
    };
    let bitmap = recognizer_bitmap(pixels)?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut text = String::new();
    for line in result.Lines()? {
        let line = line.Text()?.to_string_lossy();
        ensure!(
            text.len() + line.len() < crate::ocr::MAX_TEXT_BYTES,
            "The recognized text is too long"
        );
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&line);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_picture_has_no_text_and_an_unknown_language_is_refused() {
        if languages().unwrap().is_empty() {
            return; // Windows Server runners may ship without any recognizer.
        }
        let blank = image::RgbaImage::from_pixel(200, 80, image::Rgba([255; 4]));
        assert_eq!(recognize(blank.clone(), "").unwrap(), "");
        assert!(recognize(blank, "tlh").is_err());
    }

    #[test]
    fn the_recognizer_gets_the_same_pixels_as_from_a_conversion() {
        use windows::Storage::Streams::{Buffer, DataReader};
        let bytes = |bitmap: &SoftwareBitmap| {
            let buffer = Buffer::Create(256 * 256 * 4).unwrap();
            bitmap.CopyToBuffer(&buffer).unwrap();
            let mut bytes = vec![0; 256 * 256 * 4];
            DataReader::FromBuffer(&buffer)
                .unwrap()
                .ReadBytes(&mut bytes)
                .unwrap();
            bytes
        };
        // Every value with every alpha.
        let picture = image::RgbaImage::from_fn(256, 256, |x, y| {
            image::Rgba([x as u8, 255 - x as u8, (x / 2) as u8, y as u8])
        });
        let writer = DataWriter::new().unwrap();
        writer.WriteBytes(picture.as_raw()).unwrap();
        let converted = SoftwareBitmap::ConvertWithAlpha(
            &SoftwareBitmap::CreateCopyFromBuffer(
                &writer.DetachBuffer().unwrap(),
                BitmapPixelFormat::Rgba8,
                256,
                256,
            )
            .unwrap(),
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
        )
        .unwrap();
        let (direct, converted) = (bytes(&recognizer_bitmap(picture).unwrap()), bytes(&converted));
        // Windows may round the other way; opaque pixels must be identical.
        for (left, right) in direct.as_chunks::<4>().0.iter().zip(converted.as_chunks::<4>().0) {
            let rounding = u8::from(left[3] != 255);
            assert!(
                left[3] == right[3]
                    && left.iter().zip(right).all(|(left, right)| left.abs_diff(*right) <= rounding),
                "{left:?} {right:?}"
            );
        }
    }

    /// Letters drawn as plain strokes, so the test needs no font file.
    #[test]
    fn drawn_letters_are_read() {
        let available = languages().unwrap();
        let Some((tag, _)) = available
            .iter()
            .find(|(tag, _)| tag.starts_with("en") || tag.starts_with("de"))
        else {
            return;
        };
        let glyphs = [
            ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
            ["#####", "#....", "#....", "####.", "#....", "#....", "#####"],
            ["#....", "#....", "#....", "#....", "#....", "#....", "#####"],
            ["#####", "#....", "#....", "####.", "#....", "#....", "#...."],
        ];
        let mut picture = image::RgbaImage::from_pixel(420, 160, image::Rgba([255; 4]));
        for (index, glyph) in glyphs.iter().enumerate() {
            for (row, line) in glyph.iter().enumerate() {
                for (column, _) in line.bytes().enumerate().filter(|(_, dot)| *dot == b'#') {
                    let (left, top) = (40 + index * 84 + column * 10, 40 + row * 10);
                    for (x, y) in (0..10).flat_map(|x| (0..10).map(move |y| (x, y))) {
                        picture.put_pixel(
                            (left + x) as u32,
                            (top + y) as u32,
                            image::Rgba([0, 0, 0, 255]),
                        );
                    }
                }
            }
        }
        assert_eq!(recognize(picture, tag).unwrap().replace(' ', ""), "HELF");
    }
}
