//! Chooses the up to 256 colors of one GIF picture and gives every pixel its color.
//!
//! Screens repeat few colors, so each found color is remembered instead of searched again. That
//! changes nothing about the result.

use color_quant::NeuQuant;

/// Pixels the palette is chosen from. More improve it a little and take much longer.
const MOST_SAMPLES: usize = 120_000;
/// The same while a recording runs.
const QUICK_SAMPLES: usize = 40_000;
/// Remembered colors per thread, 256 KiB.
const REMEMBERED: usize = 1 << 16;
const MOST_THREADS: usize = 4;
/// Smaller parts are not worth a thread.
const PIXELS_PER_THREAD: usize = 100_000;

/// Takes red, green and blue bytes; returns one index per pixel and the palette.
pub(crate) fn choose(rgb: &[u8], quick: bool) -> (Vec<u8>, Vec<u8>) {
    let pixels = rgb.as_chunks::<3>().0;
    if let Some(colors) = few_colors(pixels) {
        let palette = colors
            .iter()
            .flat_map(|color| [(color >> 16) as u8, (color >> 8) as u8, *color as u8])
            .collect();
        let index = |pixel| colors.binary_search(&number(pixel)).unwrap_or(0) as u8;
        return (indexes(pixels, index), palette);
    }
    let most = if quick { QUICK_SAMPLES } else { MOST_SAMPLES };
    let network = NeuQuant::new(1, 256, &samples(pixels, most));
    let index = |[red, green, blue]: [u8; 3]| network.index_of(&[red, green, blue, 255]) as u8;
    (indexes(pixels, index), network.color_map_rgb())
}

fn number([red, green, blue]: [u8; 3]) -> u32 {
    u32::from_be_bytes([0, red, green, blue])
}

fn slot(color: u32) -> usize {
    (color.wrapping_mul(0x9E37_79B1) >> 16) as usize % REMEMBERED
}

/// All colors in order, or `None` when a palette cannot hold them.
fn few_colors(pixels: &[[u8; 3]]) -> Option<Vec<u32>> {
    let mut colors = Vec::with_capacity(257);
    let mut last = None;
    for pixel in pixels {
        if last == Some(pixel) {
            continue;
        }
        last = Some(pixel);
        let color = number(*pixel);
        if let Err(place) = colors.binary_search(&color) {
            if colors.len() == 256 {
                return None;
            }
            colors.insert(place, color);
        }
    }
    Some(colors)
}

/// Pixels from all over the picture, as red, green, blue and full opacity.
fn samples(pixels: &[[u8; 3]], most: usize) -> Vec<u8> {
    let count = (pixels.len() / 10).clamp(1_000, most).min(pixels.len());
    let mut samples = Vec::with_capacity(count * 4);
    for number in 0..count as u64 {
        // Steps of the golden ratio cover the picture evenly without following its columns.
        let part = number.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let place = (u128::from(part) * pixels.len() as u128) >> 64;
        let [red, green, blue] = pixels[place as usize];
        samples.extend_from_slice(&[red, green, blue, 255]);
    }
    samples
}

fn indexes(pixels: &[[u8; 3]], index: impl Fn([u8; 3]) -> u8 + Sync) -> Vec<u8> {
    let mut indexes = vec![0; pixels.len()];
    let threads = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MOST_THREADS)
        .min(pixels.len() / PIXELS_PER_THREAD)
        .max(1);
    if threads == 1 {
        fill(pixels, &mut indexes, &index);
        return indexes;
    }
    let part = pixels.len().div_ceil(threads);
    std::thread::scope(|scope| {
        let mut parts = pixels.chunks(part).zip(indexes.chunks_mut(part));
        let own = parts.next();
        for (pixels, indexes) in parts {
            let index = &index;
            scope.spawn(move || fill(pixels, indexes, index));
        }
        if let Some((pixels, indexes)) = own {
            fill(pixels, indexes, &index);
        }
    });
    indexes
}

fn fill(pixels: &[[u8; 3]], indexes: &mut [u8], index: &impl Fn([u8; 3]) -> u8) {
    // Small changes need no memory of their own.
    if pixels.len() < REMEMBERED / 8 {
        for (pixel, to) in pixels.iter().zip(indexes) {
            *to = index(*pixel);
        }
        return;
    }
    // Color and index in one number. Every place starts with black, which is right anywhere.
    let mut remembered = vec![u32::from(index([0; 3])); REMEMBERED];
    for (pixel, to) in pixels.iter().zip(indexes) {
        let color = number(*pixel);
        let known = &mut remembered[slot(color)];
        if *known >> 8 != color {
            *known = color << 8 | u32::from(index(*pixel));
        }
        *to = *known as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize, color: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        (0..width * height)
            .flat_map(|place| color(place % width, place / width))
            .collect()
    }

    #[test]
    fn up_to_256_colors_stay_exact() {
        for count in [1usize, 2, 256] {
            // Large enough for several threads, and black is not the first color.
            let rgb = picture(900, 500, |x, y| {
                let color = (x / 3 + y * 7) % count;
                [255 - color as u8, (color * 5) as u8, 9]
            });
            let (indexes, palette) = choose(&rgb, true);
            assert_eq!(palette.len(), count * 3);
            for (pixel, index) in rgb.as_chunks::<3>().0.iter().zip(&indexes) {
                assert_eq!(pixel, &palette[usize::from(*index) * 3..][..3]);
            }
        }
        assert_eq!(choose(&[], true), (Vec::new(), Vec::new()));
    }

    #[test]
    fn remembering_and_threads_give_the_same_colors_as_searching() {
        let rgb = picture(900, 500, |x, y| {
            [(x * 255 / 900) as u8, (y * 255 / 500) as u8, ((x * y) >> 5) as u8]
        });
        let pixels = rgb.as_chunks::<3>().0;
        let network = NeuQuant::new(1, 256, &samples(pixels, MOST_SAMPLES));
        let palette = network.color_map_rgb();
        let (indexes, chosen) = choose(&rgb, false);
        assert_eq!(palette, chosen);
        let mut error = 0u64;
        for (pixel, index) in pixels.iter().zip(&indexes) {
            let [red, green, blue] = *pixel;
            assert_eq!(usize::from(*index), network.index_of(&[red, green, blue, 255]));
            let color = &palette[usize::from(*index) * 3..][..3];
            error += (pixel.iter().zip(color))
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum::<u64>();
        }
        assert!(error / (rgb.len() as u64) < 12, "colors are far off: {error}");
    }

    /// Prints times and quality beside the former way.
    #[test]
    #[ignore = "measurement only: a few seconds of CPU, no windows or files"]
    fn color_speed_and_quality() {
        use std::time::Instant;
        let noise = |x: usize, y: usize| ((x * 7919) ^ (y * 104_729) ^ (x * y)) % 9;
        let video = |x: usize, y: usize| {
            let (a, b) = (x as f64 / 2560.0, y as f64 / 1440.0);
            let n = noise(x, y) as f64;
            [
                (120.0 + 110.0 * (a * 7.0 + b * 3.0).sin() + n) as u8,
                (110.0 + 90.0 * (b * 9.0 - a * 2.0).cos() + n) as u8,
                (110.0 + 100.0 * ((a - 0.5) * (b - 0.4) * 20.0).sin() + n) as u8,
            ]
        };
        let screen = |x: usize, y: usize| match (x, y) {
            (1280..2300, 480..1150) => video(x, y),
            _ if y % 24 < 14 && (x / 3 * 7919 + y / 2 * 104_729) % 5 < 2 => [40, 44, 52],
            _ => [246, 247, 249],
        };
        let quality = |rgb: &[u8], indexes: &[u8], palette: &[u8]| {
            let error: f64 = rgb
                .as_chunks::<3>()
                .0
                .iter()
                .zip(indexes)
                .flat_map(|(pixel, index)| {
                    let color = &palette[usize::from(*index) * 3..][..3];
                    pixel.iter().zip(color).map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2))
                })
                .sum();
            10.0 * (65_025.0 * rgb.len() as f64 / error).log10()
        };
        for (name, width, height, rgb) in [
            ("video 1440p", 2560, 1440, picture(2560, 1440, video)),
            ("screen 1440p", 2560, 1440, picture(2560, 1440, screen)),
            ("small change", 300, 200, picture(300, 200, video)),
        ] {
            let mut times = [Vec::new(), Vec::new()];
            let mut results = [0.0; 2];
            for _ in 0..7 {
                let start = Instant::now();
                let old = gif::Frame::from_rgb_speed(width, height, &rgb, 10);
                times[0].push(start.elapsed());
                let start = Instant::now();
                let (indexes, palette) = choose(&rgb, true);
                times[1].push(start.elapsed());
                results = [
                    quality(&rgb, &old.buffer, old.palette.as_deref().unwrap()),
                    quality(&rgb, &indexes, &palette),
                ];
            }
            times.iter_mut().for_each(|times| times.sort());
            println!(
                "{name}: {:.1?} -> {:.1?}, PSNR {:.2} -> {:.2} dB",
                times[0][3], times[1][3], results[0], results[1]
            );
        }
    }
}
