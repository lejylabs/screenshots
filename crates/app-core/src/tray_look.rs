//! What the tray icon shows at the moment, drawn the same way on every system.

/// Steps of an upload; each one is a new icon, so a large file does not redraw it all the time.
const UPLOAD_STEPS: u64 = 20;
pub(crate) const TRAY_ICON_SIZE: usize = 32;
/// The app icon in this size, already decoded: a PNG decoder would cost memory in the idle tray.
const LOGO: &[u8; TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4] = include_bytes!("../assets/tray-32.rgba");

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TrayActivity {
    #[default]
    Idle,
    Working,
    Recording,
    Paused,
    /// Twentieths of the data.
    Uploading(u8),
    Uploaded,
    Failed,
}

impl TrayActivity {
    pub fn uploading(progress: crate::UploadProgress) -> Self {
        let step = u128::from(progress.prepared) * u128::from(UPLOAD_STEPS)
            / u128::from(progress.total.max(1));
        Self::Uploading(step.min(UPLOAD_STEPS.into()) as u8)
    }

    /// The English text beside the program name; nothing while idle.
    pub fn text(self) -> Option<String> {
        Some(match self {
            Self::Idle => return None,
            Self::Working => "Working…".into(),
            Self::Recording => "Recording…".into(),
            Self::Paused => "Recording paused".into(),
            // Nothing is known yet, or the first step is not done.
            Self::Uploading(0) => "Uploading…".into(),
            Self::Uploading(step) => {
                format!("Uploading {} %", u64::from(step) * 100 / UPLOAD_STEPS)
            }
            Self::Uploaded => "Uploaded".into(),
            Self::Failed => "Upload failed".into(),
        })
    }

    /// RGBA, `TRAY_ICON_SIZE` in both directions.
    pub(crate) fn pixels(self) -> Vec<u8> {
        const CORAL: [u8; 3] = [240, 96, 58];
        const DARK: [u8; 3] = [24, 24, 24];
        const WHITE: [u8; 3] = [255, 255, 255];
        const GREEN: [u8; 3] = [34, 197, 94];
        const RED: [u8; 3] = [229, 53, 53];
        const AMBER: [u8; 3] = [245, 158, 11];
        if let Self::Uploading(step) = self {
            let mut icon = Canvas(vec![0; LOGO.len()]);
            icon.rectangle(3..29, 1..21, CORAL);
            // An arrow upwards in place of the logo.
            for row in 0..7 {
                icon.rectangle(15 - row..17 + row, 4 + row..5 + row, WHITE);
            }
            icon.rectangle(13..19, 11..18, WHITE);
            icon.rectangle(1..31, 23..31, DARK);
            let filled = 28 * usize::from(step).min(UPLOAD_STEPS as usize) / UPLOAD_STEPS as usize;
            icon.rectangle(2..2 + filled, 24..30, GREEN);
            return icon.0;
        }
        let mut icon = Canvas(LOGO.to_vec());
        let badge = match self {
            Self::Idle | Self::Uploading(_) => return icon.0,
            Self::Recording | Self::Failed => RED,
            Self::Working | Self::Paused => AMBER,
            Self::Uploaded => GREEN,
        };
        icon.circle(21., 21., 11., DARK);
        icon.circle(21., 21., 9.5, badge);
        match self {
            Self::Recording => icon.circle(21., 21., 4., WHITE),
            Self::Paused => {
                icon.rectangle(17..20, 16..26, WHITE);
                icon.rectangle(22..25, 16..26, WHITE);
            }
            Self::Working => {
                for x in [16., 21., 26.] {
                    icon.circle(x, 21., 1.7, WHITE);
                }
            }
            Self::Uploaded => {
                icon.line((16., 21.), (20., 25.), WHITE);
                icon.line((20., 25.), (26.5, 17.), WHITE);
            }
            Self::Failed => {
                icon.line((17., 17.), (25., 25.), WHITE);
                icon.line((25., 17.), (17., 25.), WHITE);
            }
            Self::Idle | Self::Uploading(_) => {}
        }
        icon.0
    }
}

struct Canvas(Vec<u8>);

impl Canvas {
    fn blend(&mut self, x: usize, y: usize, color: [u8; 3], cover: f32) {
        let cover = cover.clamp(0., 1.);
        if cover == 0. {
            return;
        }
        let pixel = &mut self.0[(y * TRAY_ICON_SIZE + x) * 4..][..4];
        let below = f32::from(pixel[3]) / 255. * (1. - cover);
        let alpha = cover + below;
        for (old, new) in pixel.iter_mut().zip(color) {
            *old = ((f32::from(new) * cover + f32::from(*old) * below) / alpha).round() as u8;
        }
        pixel[3] = (alpha * 255.).round() as u8;
    }

    fn rectangle(
        &mut self,
        columns: std::ops::Range<usize>,
        rows: std::ops::Range<usize>,
        color: [u8; 3],
    ) {
        for y in rows {
            for x in columns.clone() {
                self.blend(x, y, color, 1.);
            }
        }
    }

    /// Covers every pixel by how far `distance` puts it inside the edge.
    fn shape(&mut self, color: [u8; 3], distance: impl Fn(f32, f32) -> f32) {
        for y in 0..TRAY_ICON_SIZE {
            for x in 0..TRAY_ICON_SIZE {
                self.blend(x, y, color, 0.5 - distance(x as f32 + 0.5, y as f32 + 0.5));
            }
        }
    }

    fn circle(&mut self, x: f32, y: f32, radius: f32, color: [u8; 3]) {
        self.shape(color, |px, py| (px - x).hypot(py - y) - radius);
    }

    fn line(&mut self, from: (f32, f32), to: (f32, f32), color: [u8; 3]) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        self.shape(color, |px, py| {
            let along = ((px - from.0) * dx + (py - from.1) * dy) / (dx * dx + dy * dy);
            let along = along.clamp(0., 1.);
            (px - from.0 - along * dx).hypot(py - from.1 - along * dy) - 1.5
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_idle_tray_shows_the_app_icon() {
        let icon = include_bytes!("../../../packaging/linux/hicolor/32.png");
        let icon = image::load_from_memory(icon).unwrap().into_rgba8();
        assert_eq!(TrayActivity::Idle.pixels(), icon.into_raw());
    }

    #[test]
    fn upload_steps_are_few_and_end_at_the_total() {
        let step = |prepared, total| {
            TrayActivity::uploading(crate::UploadProgress { prepared, total })
        };
        assert_eq!(step(0, 0), TrayActivity::Uploading(0));
        assert_eq!(step(49, 1000), TrayActivity::Uploading(0));
        assert_eq!(step(50, 1000), TrayActivity::Uploading(1));
        assert_eq!(step(u64::MAX, u64::MAX), TrayActivity::Uploading(20));
        assert_eq!(step(0, 0).text().unwrap(), "Uploading…");
        assert_eq!(step(450, 1000).text().unwrap(), "Uploading 45 %");
    }

    #[test]
    fn every_activity_has_its_own_picture_and_text() {
        let all = [
            TrayActivity::Idle,
            TrayActivity::Working,
            TrayActivity::Recording,
            TrayActivity::Paused,
            TrayActivity::Uploading(0),
            TrayActivity::Uploading(10),
            TrayActivity::Uploading(255),
            TrayActivity::Uploaded,
            TrayActivity::Failed,
        ];
        let pictures: std::collections::HashSet<_> =
            all.iter().map(|activity| activity.pixels()).collect();
        assert_eq!(pictures.len(), all.len());
        assert!(pictures.iter().all(|picture| picture.len() == 32 * 32 * 4));
        let texts: std::collections::HashSet<_> =
            all.iter().map(|activity| activity.text()).collect();
        assert_eq!(texts.len(), all.len());
    }
}
