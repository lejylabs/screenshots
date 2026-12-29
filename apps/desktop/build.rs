//! Embeds the Windows icon. The resource file is written here directly, so this needs no resource
//! compiler. The application manifest comes from gpui.
use std::{env, fs, path::Path};

const ICON: &str = "../../packaging/windows/shotlet.ico";

/// Windows loads these with their first call instead of at every start. The tray needs none of
/// them, and each one costs memory. Windows N has no mfplat.dll and mfreadwrite.dll at all.
const LOADED_ON_USE: [&str; 9] = [
    "crypt32.dll",
    "d3d11.dll",
    "dcomp.dll",
    "dxgi.dll",
    "mf.dll",
    "mfplat.dll",
    "mfreadwrite.dll",
    "uiautomationcore.dll",
    "winmm.dll",
];

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    let is = |name: &str, value: &str| env::var(name).is_ok_and(|found| found == value);
    if !is("CARGO_CFG_TARGET_OS", "windows") || !is("CARGO_CFG_TARGET_ENV", "msvc") {
        return;
    }
    let mut resources = Vec::new();
    entry(&mut resources, 0, 0, &[]); // Marks a 32-bit resource file.
    // An .ico file holds the same list as the resource, but with file offsets in place of numbers.
    let icon = fs::read(ICON).unwrap();
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    let mut group = icon[..6].to_vec();
    for (index, listed) in icon[6..].as_chunks::<16>().0.iter().take(count.into()).enumerate() {
        let number = |at: usize| u32::from_le_bytes(listed[at..at + 4].try_into().unwrap()) as usize;
        let (id, size, offset) = (index as u16 + 1, number(8), number(12));
        group.extend(&listed[..12]);
        group.extend(id.to_le_bytes());
        entry(&mut resources, 3, id, &icon[offset..offset + size]);
    }
    entry(&mut resources, 14, 1, &group);
    let path = Path::new(&env::var_os("OUT_DIR").unwrap()).join("shotlet.res");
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
