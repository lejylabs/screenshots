//! The last selected region, kept over a restart in a small file of its own.
use crate::{CaptureSettings, RememberedRegion};
use anyhow::{Context as _, Result, ensure};
use std::{fs, path::Path};

const FILE: &str = "last-region.json";
const MOST: u64 = 4096;

/// The region of the last session. Anything unreadable counts as none.
pub fn load_last_region() -> Option<RememberedRegion> {
    read(&CaptureSettings::config_path().ok()?.with_file_name(FILE))
}

pub fn save_last_region(region: &RememberedRegion) -> Result<()> {
    write(
        &CaptureSettings::config_path()?.with_file_name(FILE),
        region,
    )
}

fn read(path: &Path) -> Option<RememberedRegion> {
    if fs::metadata(path).ok()?.len() > MOST {
        return None;
    }
    let region: RememberedRegion = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    region.is_plausible().then_some(region)
}

fn write(path: &Path, region: &RememberedRegion) -> Result<()> {
    let parent = path.parent().context("Invalid settings path")?;
    crate::history::ensure_storage_directory(parent)?;
    let bytes = serde_json::to_vec(region)?;
    ensure!(
        bytes.len() as u64 <= MOST,
        "The region description is too long"
    );
    let part = parent.join(format!("region-{}.part", uuid::Uuid::new_v4()));
    let result = fs::write(&part, bytes).and_then(|()| fs::rename(&part, path));
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    Ok(result?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_region_survives_a_restart_and_damage_counts_as_none() -> Result<()> {
        let root = std::env::temp_dir().join(format!("last-region-{}", uuid::Uuid::new_v4()));
        let path = root.join(FILE);
        assert!(read(&path).is_none());
        let display = crate::DisplayInfo {
            id: "7".into(),
            name: "test".into(),
            x: -100,
            y: 0,
            width: 100,
            height: 50,
            scale_factor: 1.,
            rotation: 0.,
            is_primary: false,
            mac_coordinates: None,
        };
        let area = crate::PixelRegion {
            x: 10,
            y: 5,
            width: 20,
            height: 30,
        };
        if !cfg!(target_os = "macos") {
            write(&path, &RememberedRegion::from_display(&display, area)?)?;
            assert_eq!(read(&path).context("no region")?.area(), area);
            // An area outside of its display.
            let text = fs::read_to_string(&path)?.replace("\"width\":20", "\"width\":200");
            fs::write(&path, text)?;
            assert!(read(&path).is_none());
        }
        fs::remove_dir_all(root).ok();
        Ok(())
    }
}
