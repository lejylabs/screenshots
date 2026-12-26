//! Decodes exported images with the installed FFmpeg, so that a shared mistake in our
//! encoder and decoder libraries cannot hide. Synthetic pixels only.
mod support;

use image::{Rgba, RgbaImage, imageops};
use serde_json::json;
use std::{path::Path, process::Command};
use support::{Fixture, read, success};

fn ffmpeg(path: &Path, frames: u32) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-fps_mode", "passthrough", "-frames:v", &frames.to_string()])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .expect("FFmpeg must be installed");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}

/// Includes hidden color below zero alpha and partial alpha.
fn source() -> RgbaImage {
    RgbaImage::from_fn(3, 5, |x, y| {
        Rgba([
            (x * 71 + y * 19) as u8,
            (x * 29 + y * 61) as u8,
            (x * 47 + y * 37 + 13) as u8,
            [0, 128, 255][((x + y) % 3) as usize],
        ])
    })
}

#[test]
#[ignore = "requires an installed FFmpeg"]
fn converted_and_stripped_images_keep_exact_rgba() {
    let f = Fixture::new("decode-images");
    let input = f.path("input.png");
    let pixels = source();
    pixels.save(&input).unwrap();
    let original = read(&input);
    let convert = |from: &Path, to: &Path, extra: &[&str]| {
        let output = f.command().args(["image", "convert"]).args([from, to]).args(extra).output();
        success(output.unwrap()).remove(0)
    };
    for format in ["bmp", "tiff"] {
        let plain = f.path(&format!("plain.{format}"));
        let summary = convert(&input, &plain, &[]);
        assert_eq!(summary, json!({"format":format,"width":3,"height":5}));
        assert_eq!(ffmpeg(&plain, 1), *pixels.as_raw(), "{format}");
        let turned = f.path(&format!("turned.{format}"));
        convert(&input, &turned, &["--rotate", "90", "--flip-horizontal"]);
        let expected = imageops::flip_horizontal(&imageops::rotate90(&pixels));
        assert_eq!(ffmpeg(&turned, 1), *expected.as_raw(), "{format}");
        // The content decides the input format, not the file name.
        let renamed = f.path(&format!("{format}.dat"));
        std::fs::copy(&plain, &renamed).unwrap();
        let decoded = f.path(&format!("from-{format}.png"));
        convert(&renamed, &decoded, &[]);
        assert_eq!(ffmpeg(&decoded, 1), *pixels.as_raw(), "{format}");
    }
    assert_eq!(read(&input), original);
    f.no_user_state();
}

#[test]
#[ignore = "requires an installed FFmpeg"]
fn assembled_gif_clears_each_frame_and_keeps_visible_pixels() {
    let f = Fixture::new("decode-gif");
    let red = RgbaImage::from_pixel(3, 2, Rgba([255, 0, 0, 255]));
    let mut clear = RgbaImage::from_pixel(3, 2, Rgba([17, 39, 85, 0]));
    clear.put_pixel(1, 0, Rgba([0, 0, 255, 255]));
    let green = RgbaImage::from_pixel(3, 2, Rgba([0, 255, 0, 255]));
    let mut command = f.command();
    let output = f.path("animation.gif");
    command.arg("gif").arg(&output).args(["--delay-ms", "120"]);
    let mut expected: Vec<u8> = Vec::new();
    for (index, frame) in [red, clear, green].iter().enumerate() {
        let path = f.path(&format!("frame-{index}.png"));
        frame.save(&path).unwrap();
        command.arg(path);
        expected.extend(frame.as_raw());
    }
    let summary = success(command.output().unwrap()).remove(0);
    assert_eq!(summary, json!({"format":"gif","frames":3,"delay_ms":120}));
    let decoded = ffmpeg(&output, 3);
    assert_eq!(decoded.len(), expected.len());
    for (actual, expected) in decoded.chunks(4).zip(expected.chunks(4)) {
        assert_eq!(actual[3], expected[3], "disposal kept an earlier frame");
        assert!(expected[3] == 0 || actual == expected);
    }
    let bytes = read(&output);
    // Graphic control block: restore to background, 12 hundredths of a second.
    let controls = bytes.windows(3).enumerate().filter(|(_, start)| *start == [0x21, 0xf9, 4]);
    let controls: Vec<_> = controls.map(|(at, _)| &bytes[at + 3..at + 6]).collect();
    assert_eq!(controls.len(), 3);
    assert!(controls.iter().all(|block| block[0] >> 2 & 7 == 2 && block[1..] == [12, 0]));
    assert!(!bytes.windows(11).any(|window| window == b"NETSCAPE2.0"));
    f.no_user_state();
}
