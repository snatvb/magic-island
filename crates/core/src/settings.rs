use std::collections::BTreeMap;

use crate::pricing::ModelPrice;

pub const DEFAULT_SESSION_FILTERS: [&str; 2] = ["-t3code-claude-title-", "--t3-scratch-"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    #[default]
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case")]
pub enum Placement {
    Snapped { anchor: Anchor },
    Free { x: i32, y: i32 },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Position {
    #[serde(default)]
    pub monitor: Option<String>,
    #[serde(default = "snapped_to_center")]
    pub placement: Placement,
}

fn snapped_to_center() -> Placement {
    Placement::Snapped {
        anchor: Anchor::TopCenter,
    }
}

impl Default for Position {
    fn default() -> Self {
        Position {
            monitor: None,
            placement: snapped_to_center(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub position: Position,
    #[serde(default)]
    pub prices: BTreeMap<String, ModelPrice>,
    #[serde(default = "default_session_filters")]
    pub session_filters: Vec<String>,
}

fn default_session_filters() -> Vec<String> {
    DEFAULT_SESSION_FILTERS
        .iter()
        .map(|filter| filter.to_string())
        .collect()
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            position: Position::default(),
            prices: BTreeMap::new(),
            session_filters: default_session_filters(),
        }
    }
}

#[derive(Debug)]
pub struct SettingsError(toml::de::Error);

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "settings.toml is invalid: {}", self.0)
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    pub fn from_toml(text: &str) -> Result<Settings, SettingsError> {
        toml::from_str(text).map_err(SettingsError)
    }

    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("settings always serialize")
    }
}

pub fn with_position(text: &str, position: &Position) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.insert(
        "position".to_string(),
        toml::Value::try_from(position).ok()?,
    );
    toml::to_string(&table).ok()
}

pub fn with_prices(text: &str, prices: &BTreeMap<String, ModelPrice>) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    table.remove("prices");
    if !prices.is_empty() {
        table.insert("prices".to_string(), toml::Value::try_from(prices).ok()?);
    }
    toml::to_string(&table).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(
        input: f64,
        output: f64,
        cache_read: f64,
        cache_write_5m: f64,
        cache_write_1h: f64,
    ) -> ModelPrice {
        ModelPrice {
            input,
            output,
            cache_read,
            cache_write_5m,
            cache_write_1h,
        }
    }

    fn sample() -> Settings {
        Settings {
            position: Position {
                monitor: Some("\\\\.\\DISPLAY2".to_string()),
                placement: Placement::Snapped {
                    anchor: Anchor::TopCenter,
                },
            },
            prices: BTreeMap::from([(
                "qwen3.8-flash-next".to_string(),
                price(0.5, 2.0, 0.05, 0.0, 0.0),
            )]),
            session_filters: DEFAULT_SESSION_FILTERS
                .iter()
                .map(|filter| filter.to_string())
                .collect(),
        }
    }

    const SAMPLE_TOML: &str = r#"session_filters = ["-t3code-claude-title-", "--t3-scratch-"]

[position]
monitor = "\\\\.\\DISPLAY2"

[position.placement]
mode = "snapped"
anchor = "top-center"

[prices."qwen3.8-flash-next"]
input = 0.5
output = 2.0
cache_read = 0.05
cache_write_5m = 0.0
cache_write_1h = 0.0
"#;

    #[test]
    fn empty_file_is_default() {
        assert_eq!(Settings::from_toml("").unwrap(), Settings::default());
    }

    #[test]
    fn defaults_are_primary_monitor_snapped_top_center_with_builtin_filters() {
        let settings = Settings::default();
        assert_eq!(settings.position.monitor, None);
        assert_eq!(
            settings.position.placement,
            Placement::Snapped {
                anchor: Anchor::TopCenter
            }
        );
        assert!(settings.prices.is_empty());
        assert_eq!(
            settings.session_filters,
            vec!["-t3code-claude-title-", "--t3-scratch-"]
        );
    }

    #[test]
    fn default_round_trips() {
        let text = Settings::default().to_toml();
        assert_eq!(Settings::from_toml(&text).unwrap(), Settings::default());
    }

    #[test]
    fn full_example_parses() {
        assert_eq!(Settings::from_toml(SAMPLE_TOML).unwrap(), sample());
    }

    #[test]
    fn free_placement_parses() {
        let settings =
            Settings::from_toml("[position.placement]\nmode = \"free\"\nx = -1500\ny = 40")
                .unwrap();
        assert_eq!(
            settings.position.placement,
            Placement::Free { x: -1500, y: 40 }
        );
        assert_eq!(settings.position.monitor, None);
    }

    #[test]
    fn partial_file_takes_defaults() {
        let settings = Settings::from_toml(
            r#"[position]
monitor = "\\\\.\\DISPLAY1""#,
        )
        .unwrap();
        assert_eq!(
            settings.position.monitor,
            Some("\\\\.\\DISPLAY1".to_string())
        );
        assert_eq!(
            settings.position.placement,
            Placement::Snapped {
                anchor: Anchor::TopCenter
            }
        );
        assert!(settings.prices.is_empty());
        assert_eq!(
            settings.session_filters,
            Settings::default().session_filters
        );
    }

    #[test]
    fn explicit_empty_session_filters_stays_empty() {
        let settings = Settings::from_toml("session_filters = []").unwrap();
        assert_eq!(settings.session_filters, Vec::<String>::new());
    }

    #[test]
    fn partial_price_missing_fields_are_zero() {
        let settings = Settings::from_toml("[prices.\"m\"]\ninput = 1.0").unwrap();
        assert_eq!(settings.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn price_with_wrong_type_is_error() {
        assert!(Settings::from_toml("[prices.\"m\"]\ninput = \"abc\"").is_err());
    }

    #[test]
    fn unknown_placement_mode_is_error() {
        assert!(Settings::from_toml("[position.placement]\nmode = \"orbit\"").is_err());
    }

    #[test]
    fn free_placement_without_y_is_error() {
        assert!(Settings::from_toml("[position.placement]\nmode = \"free\"\nx = 1").is_err());
    }

    #[test]
    fn unknown_top_level_and_table_keys_are_ignored() {
        let settings = Settings::from_toml("unknown = 1\n[extra]\nk = 2").unwrap();
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn unknown_keys_inside_position_and_price_are_ignored() {
        let text = "[position]\nbogus = 1\n[position.placement]\nmode = \"snapped\"\nanchor = \"bottom-right\"\njunk = true\n[prices.\"m\"]\ninput = 1.0\nextra = \"x\"";
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(
            settings.position.placement,
            Placement::Snapped {
                anchor: Anchor::BottomRight
            }
        );
        assert_eq!(settings.prices["m"], price(1.0, 0.0, 0.0, 0.0, 0.0));
    }

    #[test]
    fn malformed_toml_is_error() {
        assert!(Settings::from_toml("not toml = = =").is_err());
    }

    #[test]
    fn error_is_displayable_std_error() {
        let error = Settings::from_toml("not toml = = =").unwrap_err();
        let as_std: &dyn std::error::Error = &error;
        assert!(!as_std.to_string().is_empty());
        assert!(error.to_string().contains("invalid"));
    }

    #[test]
    fn rich_settings_round_trip() {
        let settings = Settings {
            position: Position {
                monitor: Some("\\\\.\\DISPLAY3".to_string()),
                placement: Placement::Free { x: 300, y: -20 },
            },
            prices: BTreeMap::from([
                ("a".to_string(), price(1.0, 2.0, 3.0, 4.0, 5.0)),
                ("b".to_string(), price(0.25, 0.5, 0.0, 0.0, 0.0)),
                ("c".to_string(), price(0.0, 0.0, 0.0, 0.125, 0.25)),
            ]),
            session_filters: vec!["custom-one".to_string(), "custom-two".to_string()],
        };
        let text = settings.to_toml();
        assert_eq!(Settings::from_toml(&text).unwrap(), settings);
    }

    #[test]
    fn every_anchor_parses_from_kebab_name_and_round_trips() {
        let cases = [
            ("top-left", Anchor::TopLeft),
            ("top-center", Anchor::TopCenter),
            ("top-right", Anchor::TopRight),
            ("bottom-left", Anchor::BottomLeft),
            ("bottom-center", Anchor::BottomCenter),
            ("bottom-right", Anchor::BottomRight),
        ];
        for (name, anchor) in cases {
            let text = format!("[position.placement]\nmode = \"snapped\"\nanchor = \"{name}\"");
            let settings = Settings::from_toml(&text).unwrap();
            assert_eq!(
                settings.position.placement,
                Placement::Snapped { anchor },
                "anchor {name}"
            );
            let written = settings.to_toml();
            assert_eq!(
                Settings::from_toml(&written).unwrap(),
                settings,
                "round trip of anchor {name}"
            );
            assert!(
                written.contains(&format!("anchor = \"{name}\"")),
                "{written}"
            );
        }
    }

    #[test]
    fn serialized_layout_puts_arrays_before_tables() {
        let text = sample().to_toml();
        let first_table = text
            .find('[')
            .expect("serialized settings must have a table");
        let filters = text
            .find("session_filters = [")
            .expect("serialized settings must carry session_filters");
        assert!(filters < first_table, "{text}");
        assert_eq!(text.find("session_filters"), Some(0), "{text}");
        assert!(text.contains("[position.placement]"), "{text}");
        assert!(text.contains("[prices.\"qwen3.8-flash-next\"]"), "{text}");
        assert!(text.contains("mode = \"snapped\""), "{text}");
        assert!(text.contains("anchor = \"top-center\""), "{text}");
        assert!(text.contains("input = 0.5"), "{text}");
        assert!(text.contains("output = 2.0"), "{text}");
        assert!(text.contains("cache_read = 0.05"), "{text}");
        assert!(text.contains("cache_write_5m = 0.0"), "{text}");
        assert!(text.contains("cache_write_1h = 0.0"), "{text}");
        assert!(text.contains("DISPLAY2"), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap(), sample());
    }

    fn moved() -> Position {
        Position {
            monitor: Some("\\\\.\\DISPLAY1".to_string()),
            placement: Placement::Free { x: 40, y: 20 },
        }
    }

    #[test]
    fn with_position_on_empty_text_keeps_only_the_position() {
        let text = with_position("", &moved()).expect("empty text is valid");
        assert_eq!(
            Settings::from_toml(&text).unwrap(),
            Settings {
                position: moved(),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn with_position_keeps_a_hand_added_price() {
        let text = with_position(
            "[prices.\"my-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
            &moved(),
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.position, moved());
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_position_keeps_keys_this_version_does_not_know() {
        let text =
            with_position("start_hidden = true\n", &moved()).expect("unknown keys load fine");
        assert!(text.contains("start_hidden = true"), "{text}");
    }

    #[test]
    fn with_position_keeps_the_session_filters() {
        let text = with_position("session_filters = [\"-x-\"]\n", &moved())
            .expect("a valid file has a rewrite");
        assert_eq!(
            Settings::from_toml(&text).unwrap().session_filters,
            vec!["-x-"]
        );
    }

    #[test]
    fn with_position_refuses_a_half_typed_file() {
        assert_eq!(with_position("[prices.other\n", &moved()), None);
    }

    #[test]
    fn with_position_refuses_a_position_of_the_wrong_type() {
        assert_eq!(with_position("position = 5", &moved()), None);
    }

    fn one_price() -> BTreeMap<String, ModelPrice> {
        BTreeMap::from([("my-model".to_string(), price(1.0, 2.0, 0.1, 0.0, 0.0))])
    }

    #[test]
    fn with_prices_on_empty_text_writes_the_price() {
        let text = with_prices("", &one_price()).expect("empty text is valid");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_prices_keeps_the_position_and_keys_this_version_does_not_know() {
        let text = with_prices(
            "[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\nstart_hidden = true\n",
            &one_price(),
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(
            settings.position,
            Position {
                monitor: Some("\\\\.\\DISPLAY2".to_string()),
                placement: Placement::Snapped {
                    anchor: Anchor::TopCenter
                },
            }
        );
        assert!(text.contains("start_hidden = true"), "{text}");
        assert_eq!(settings.prices["my-model"], price(1.0, 2.0, 0.1, 0.0, 0.0));
    }

    #[test]
    fn with_prices_replaces_every_previous_price() {
        let text = with_prices(
            "[prices.\"a\"]\ninput = 1.0\n[prices.\"b\"]\ninput = 2.0\n",
            &one_price(),
        )
        .expect("a valid file has a rewrite");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.prices.keys().collect::<Vec<_>>(), vec!["my-model"]);
    }

    #[test]
    fn with_prices_with_an_empty_map_removes_the_prices_key() {
        let text = with_prices(
            "session_filters = [\"-x-\"]\n[prices.\"a\"]\ninput = 1.0\n",
            &BTreeMap::new(),
        )
        .expect("a valid file has a rewrite");
        assert!(!text.contains("prices"), "{text}");
        assert!(text.contains("session_filters"), "{text}");
    }

    #[test]
    fn with_prices_refuses_a_half_typed_file() {
        assert_eq!(with_prices("[prices.x\n", &one_price()), None);
    }
}
