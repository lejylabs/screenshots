//! Embeds the Windows icon. The resource file is written here directly, so this needs no resource
//! compiler. The application manifest comes from gpui-pre.
use std::{env, fs, path::Path};

const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

/// Windows loads these with their first call instead of at every start. The tray needs none of
/// them, and each one costs memory. Windows N has no mfplat.dll and mfreadwrite.dll at all.
const LOADED_ON_USE: [&str; 10] = [
    "crypt32.dll",
    "d3d11.dll",
    "dcomp.dll",
    "dxgi.dll",
    "gdiplus.dll",
    "mf.dll",
    "mfplat.dll",
    "mfreadwrite.dll",
    "uiautomationcore.dll",
    "winmm.dll",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let is = |name: &str, value: &str| env::var(name).is_ok_and(|found| found == value);
    if !is("CARGO_CFG_TARGET_OS", "windows") || !is("CARGO_CFG_TARGET_ENV", "msvc") {
        return;
    }
    let mut resources = Vec::new();
    entry(&mut resources, 0, 0, &[]); // Marks a 32-bit resource file.
    let mut group = [0u16, 1, ICON_SIZES.len() as u16].map(u16::to_le_bytes).concat();
    for (index, size) in ICON_SIZES.into_iter().enumerate() {
        let (id, image) = (index as u16 + 1, icon(size));
        group.extend([size as u8, size as u8, 0, 0]); // 256 is stored as 0.
        group.extend([1u16, 32].map(u16::to_le_bytes).concat());
        group.extend((image.len() as u32).to_le_bytes());
        group.extend(id.to_le_bytes());
        entry(&mut resources, 3, id, &image);
    }
    entry(&mut resources, 14, 1, &group);
    let path = Path::new(&env::var_os("OUT_DIR").unwrap()).join("screenshots.res");
    fs::write(&path, resources).unwrap();
    println!("cargo:rustc-link-arg-bins={}", path.display());
    println!("cargo:rustc-link-arg-bins=delayimp.lib");
    for library in LOADED_ON_USE {
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:{library}");
    }
}

fn entry(output: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    output.extend([data.len() as u32, 32].map(u32::to_le_bytes).concat());
    // Numeric type and name, then version, memory flags, language and characteristics.
    let (flags, language) = if kind == 0 { (0, 0) } else { (0x1030, 0x0409) };
    output.extend([0xffff, kind, 0xffff, id, 0, 0, flags, language, 0, 0, 0, 0].map(u16::to_le_bytes).concat());
    output.extend(data);
    output.resize(output.len().next_multiple_of(4), 0);
}

/// The tray's camera frame as an antialiased bitmap with straight alpha, bottom row first.
fn icon(size: u32) -> Vec<u8> {
    const SAMPLES: u32 = 4;
    let mut image = [40, size, size * 2, 1 | 32 << 16, 0, size * size * 4, 0, 0, 0, 0].map(u32::to_le_bytes).concat();
    for y in (0..size).rev() {
        for x in 0..size {
            let (mut body, mut lens) = (0, 0);
            for sample in 0..SAMPLES * SAMPLES {
                let unit = |pixel: u32, part: u32| (pixel as f32 + (part as f32 + 0.5) / SAMPLES as f32) * 32.0 / size as f32;
                let (x, y) = (unit(x, sample % SAMPLES), unit(y, sample / SAMPLES));
                let distance = (x - 16.0).hypot(y - 16.0);
                if distance < 6.0 {
                    lens += 1;
                } else if rounded(x, y, 2.0, 6.0, 30.0, 27.0, 4.0) || rounded(x, y, 10.0, 3.0, 22.0, 9.0, 2.0) {
                    body += 1;
                }
            }
            let covered = body + lens;
            let mix = |frame: u32, dark: u32| (frame * body + dark * lens).checked_div(covered).unwrap_or(0) as u8;
            image.extend([mix(250, 24), mix(165, 24), mix(96, 24), (covered * 255 / (SAMPLES * SAMPLES)) as u8]);
        }
    }
    // The legacy transparency mask stays empty; alpha decides.
    image.resize(image.len() + (size.div_ceil(32) * 4 * size) as usize, 0);
    image
}

fn rounded(x: f32, y: f32, left: f32, top: f32, right: f32, bottom: f32, radius: f32) -> bool {
    let dx = (left + radius - x).max(x - (right - radius)).max(0.0);
    let dy = (top + radius - y).max(y - (bottom - radius)).max(0.0);
    (left..right).contains(&x) && (top..bottom).contains(&y) && dx.hypot(dy) <= radius
}
