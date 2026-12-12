use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

impl Rgb {
    pub fn from_hex(text: &str) -> Option<Self> {
        let trimmed = text.trim();
        let digits = trimmed.strip_prefix('#').unwrap_or(trimmed);
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        Some(Self {
            red: hex_pair(digits, 0)?,
            green: hex_pair(digits, 2)?,
            blue: hex_pair(digits, 4)?,
        })
    }

    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.red, self.green, self.blue)
    }

    pub fn to_hsv(self) -> Hsv {
        let red = f32::from(self.red) / 255.0;
        let green = f32::from(self.green) / 255.0;
        let blue = f32::from(self.blue) / 255.0;
        let max = red.max(green).max(blue);
        let delta = max - red.min(green).min(blue);
        let hue_sector = if delta == 0.0 {
            0.0
        } else if max == red {
            ((green - blue) / delta).rem_euclid(6.0)
        } else if max == green {
            (blue - red) / delta + 2.0
        } else {
            (red - green) / delta + 4.0
        };
        let saturation = if max == 0.0 { 0.0 } else { delta / max };
        Hsv {
            hue: (hue_sector * 60.0).rem_euclid(360.0),
            saturation,
            value: max,
        }
    }
}

fn hex_pair(digits: &str, start: usize) -> Option<u8> {
    u8::from_str_radix(&digits[start..start + 2], 16).ok()
}

impl Hsv {
    pub fn to_rgb(self) -> Rgb {
        let hue = self.hue.rem_euclid(360.0);
        let saturation = self.saturation.clamp(0.0, 1.0);
        let value = self.value.clamp(0.0, 1.0);
        let chroma = value * saturation;
        let sector = hue / 60.0;
        let second = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
        let offset = value - chroma;
        let (red, green, blue) = match sector as u32 {
            0 => (chroma, second, 0.0),
            1 => (second, chroma, 0.0),
            2 => (0.0, chroma, second),
            3 => (0.0, second, chroma),
            4 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        Rgb {
            red: unit_to_channel(red + offset),
            green: unit_to_channel(green + offset),
            blue: unit_to_channel(blue + offset),
        }
    }
}

fn unit_to_channel(unit: f32) -> u8 {
    (unit * 255.0).round().clamp(0.0, 255.0) as u8
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Rgb::from_hex(&text)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid hex color {text:?}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgb = Rgb {
        red: 255,
        green: 0,
        blue: 0,
    };
    const GREEN: Rgb = Rgb {
        red: 0,
        green: 255,
        blue: 0,
    };
    const BLUE: Rgb = Rgb {
        red: 0,
        green: 0,
        blue: 255,
    };
    const GREY: Rgb = Rgb {
        red: 128,
        green: 128,
        blue: 128,
    };
    const BLACK: Rgb = Rgb {
        red: 0,
        green: 0,
        blue: 0,
    };
    const WHITE: Rgb = Rgb {
        red: 255,
        green: 255,
        blue: 255,
    };
    const MINT: Rgb = Rgb {
        red: 48,
        green: 209,
        blue: 88,
    };
    const YELLOW: Rgb = Rgb {
        red: 255,
        green: 214,
        blue: 10,
    };

    const HSV_TOLERANCE: f32 = 1e-3;

    fn assert_near(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < HSV_TOLERANCE,
            "{actual} vs {expected}"
        );
    }

    #[test]
    fn from_hex_reads_hash_or_bare_digits_in_any_case_after_trimming() {
        let cases = [
            ("#30D158", Some(MINT)),
            ("30d158", Some(MINT)),
            (" #30d158 ", Some(MINT)),
            ("#30D15", None),
            ("#30D1580", None),
            ("30D1580", None),
            ("#GG0000", None),
            ("", None),
            ("#fff", None),
            ("##30D158", None),
        ];
        for (text, expected) in cases {
            assert_eq!(Rgb::from_hex(text), expected, "{text:?}");
        }
    }

    #[test]
    fn to_hex_is_uppercase_with_hash() {
        assert_eq!(MINT.to_hex(), "#30D158");
    }

    #[test]
    fn hex_round_trips_every_sample_color() {
        for color in [BLACK, WHITE, MINT, YELLOW] {
            assert_eq!(Rgb::from_hex(&color.to_hex()), Some(color));
        }
    }

    #[test]
    fn hsv_of_sample_colors_matches_the_standard_formulas() {
        let cases = [
            (RED, 0.0, 1.0, 1.0),
            (GREEN, 120.0, 1.0, 1.0),
            (BLUE, 240.0, 1.0, 1.0),
            (GREY, 0.0, 0.0, 128.0 / 255.0),
        ];
        for (color, hue, saturation, value) in cases {
            let hsv = color.to_hsv();
            assert_near(hsv.hue, hue);
            assert_near(hsv.saturation, saturation);
            assert_near(hsv.value, value);
        }
    }

    #[test]
    fn hsv_round_trips_every_sample_color() {
        for color in [RED, GREEN, BLUE, GREY, MINT] {
            assert_eq!(color.to_hsv().to_rgb(), color);
        }
    }

    #[test]
    fn hue_past_a_full_turn_wraps_around() {
        let full_turn = Hsv {
            hue: 360.0,
            saturation: 1.0,
            value: 1.0,
        };
        let past_green = Hsv {
            hue: 480.0,
            saturation: 1.0,
            value: 1.0,
        };
        assert_eq!(full_turn.to_rgb(), RED);
        assert_eq!(past_green.to_rgb(), GREEN);
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Holder {
        color: Rgb,
    }

    #[test]
    fn toml_stores_rgb_as_hex_and_reads_it_back() {
        let holder = Holder { color: MINT };
        let text = toml::to_string(&holder).expect("serializes");
        assert_eq!(text.trim(), "color = \"#30D158\"");
        assert_eq!(toml::from_str::<Holder>(&text).expect("reads"), holder);
    }

    #[test]
    fn toml_rejects_an_invalid_hex_color() {
        assert!(toml::from_str::<Holder>("color = \"#30D15\"").is_err());
    }
}
