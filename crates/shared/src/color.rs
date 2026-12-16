use serde::{Deserialize, Deserializer, Serialize, Serializer};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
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
}

fn hex_pair(digits: &str, start: usize) -> Option<u8> {
    u8::from_str_radix(&digits[start..start + 2], 16).ok()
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
