//! How a color picked from the screen is written.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
    Hsv,
    Cmyk,
    /// The number many programs and Windows itself use, with blue first.
    Number,
}

impl ColorFormat {
    pub const ALL: [Self; 6] =
        [Self::Hex, Self::Rgb, Self::Hsl, Self::Hsv, Self::Cmyk, Self::Number];

    pub fn next(self) -> Self {
        let place = Self::ALL.iter().position(|format| *format == self).unwrap_or(0);
        Self::ALL[(place + 1) % Self::ALL.len()]
    }

    pub fn write(self, [red, green, blue]: [u8; 3]) -> String {
        let [r, g, b] = [red, green, blue].map(|channel| f64::from(channel) / 255.);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let range = most - least;
        let percent = |share: f64| (share * 100.).round() as u32;
        let hue = if range == 0. {
            0.
        } else if most == r {
            ((g - b) / range).rem_euclid(6.)
        } else if most == g {
            (b - r) / range + 2.
        } else {
            (r - g) / range + 4.
        };
        // 359.6° is the same as 0°, not 360°.
        let hue = (hue * 60.).round() as u32 % 360;
        match self {
            Self::Hex => format!("#{red:02X}{green:02X}{blue:02X}"),
            Self::Rgb => format!("rgb({red}, {green}, {blue})"),
            Self::Hsl => {
                let light = (most + least) / 2.;
                let depth = 1. - (2. * light - 1.).abs();
                let saturation = if range == 0. { 0. } else { range / depth };
                format!("hsl({hue}, {}%, {}%)", percent(saturation), percent(light))
            }
            Self::Hsv => {
                let saturation = if most == 0. { 0. } else { range / most };
                format!("hsv({hue}, {}%, {}%)", percent(saturation), percent(most))
            }
            Self::Cmyk => {
                let ink = |channel: f64| if most == 0. { 0 } else { percent((most - channel) / most) };
                format!("cmyk({}%, {}%, {}%, {}%)", ink(r), ink(g), ink(b), percent(1. - most))
            }
            Self::Number => u32::from_be_bytes([0, blue, green, red]).to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_written_like_other_programs_write_them() {
        let all = |color| ColorFormat::ALL.map(|format| format.write(color));
        assert_eq!(
            all([255, 128, 0]),
            [
                "#FF8000",
                "rgb(255, 128, 0)",
                "hsl(30, 100%, 50%)",
                "hsv(30, 100%, 100%)",
                "cmyk(0%, 50%, 100%, 0%)",
                "33023",
            ]
        );
        assert_eq!(all([0, 0, 0])[2..5], ["hsl(0, 0%, 0%)", "hsv(0, 0%, 0%)", "cmyk(0%, 0%, 0%, 100%)"]);
        assert_eq!(
            all([255, 255, 255])[2..5],
            ["hsl(0, 0%, 100%)", "hsv(0, 0%, 100%)", "cmyk(0%, 0%, 0%, 0%)"]
        );
        assert_eq!(ColorFormat::Hsl.write([51, 102, 204]), "hsl(220, 60%, 50%)");
        assert_eq!(ColorFormat::Hsl.write([255, 0, 1]), "hsl(0, 100%, 50%)");
    }

    #[test]
    fn next_visits_every_format_once() {
        let mut format = ColorFormat::default();
        for expected in ColorFormat::ALL {
            assert_eq!(format, expected);
            format = format.next();
        }
        assert_eq!(format, ColorFormat::Hex);
    }
}
