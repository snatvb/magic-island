mod agents;
mod choices;
mod compare;
mod font;
mod island_size;
mod link_grid_toml;
mod machine_icon;
mod model_groups;
mod panel_limits;
mod prices;
mod reading;
mod rings;
mod shares;
mod speed;
mod sync;
mod sync_changes;
mod updates;

use super::*;
use magic_island_pricing::{ModelPrice, Tier};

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
        cache_read: Some(cache_read),
        cache_write_5m: Some(cache_write_5m),
        cache_write_1h: Some(cache_write_1h),
        long_context: None,
    }
}

fn long_tier() -> Box<Tier> {
    Box::new(Tier {
        above_prompt_tokens: 200_000,
        price: price(3.0, 9.0, 0.3, 3.75, 6.0),
    })
}

fn tiered_price() -> ModelPrice {
    ModelPrice {
        long_context: Some(long_tier()),
        ..price(1.0, 2.0, 0.1, 1.25, 2.0)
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
            ModelPrice {
                input: 0.5,
                output: 2.0,
                cache_read: Some(0.05),
                ..Default::default()
            }
            .into(),
        )]),
        session_filters: DEFAULT_SESSION_FILTERS
            .iter()
            .map(|filter| filter.to_string())
            .collect(),
        share_rings: ShareRings::Money,
        share_period: SharePeriod::Week,
        ring_cache_reads: CacheReads::Counted,
        period: Period::Today,
        limit_ring: LimitRingMode::Both,
        limits_from: LimitsFrom::MostSpent,
        outer_ring: OuterRing::FiveHour,
        share_window: ShareWindow::Off,
        time_mark: TimeMark::Tint,
        show_speed: false,
        drag_hint_seen: false,
        island_speed_mode: IslandSpeedMode::Throughput,
        island_speed_window: SpeedWindow::M1,
        row_speed_window: SpeedWindow::M5,
        island_size: None,
        check_updates: UpdateCheck::ThreeHours,
        update_channel: UpdateChannel::Stable,
        font: None,
        ring_style: None,
        limit_colors: None,
        overrun_color: None,
        panel_limits: HiddenLimits::default(),
        ..Default::default()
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
    assert_eq!(settings.session_filters, vec!["-t3code-claude-title-"]);
    assert_eq!(settings.period, Period::Today);
}

#[test]
fn the_retired_default_filters_lose_the_scratch_folder_and_a_custom_list_stays() {
    let retired =
        Settings::from_toml(r#"session_filters = ["-t3code-claude-title-", "--t3-scratch-"]"#)
            .unwrap();
    assert_eq!(retired.session_filters, vec!["-t3code-claude-title-"]);
    let custom = Settings::from_toml(r#"session_filters = ["--t3-scratch-", "mine"]"#).unwrap();
    assert_eq!(custom.session_filters, vec!["--t3-scratch-", "mine"]);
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
        Settings::from_toml("[position.placement]\nmode = \"free\"\nx = -1500\ny = 40").unwrap();
    assert_eq!(
        settings.position.placement,
        Placement::Free { x: -1500, y: 40 }
    );
    assert_eq!(settings.position.monitor, None);
}

#[test]
fn the_menu_bar_placement_reads_both_mode_words_and_saves_as_menu_bar() {
    for mode in ["notch", "menu-bar"] {
        let text = format!("[position.placement]\nmode = \"{mode}\"");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings.position.placement, Placement::MenuBar, "{mode}");
    }
    let mut settings = Settings::default();
    settings.position.placement = Placement::MenuBar;
    let written = settings.to_toml();
    assert!(written.contains("mode = \"menu-bar\""), "{written}");
    assert_eq!(Settings::from_toml(&written).unwrap(), settings);
}

#[test]
fn an_unknown_placement_mode_falls_back_alone() {
    let text = format!(
        "period = \"{}\"\n\n[position.placement]\nmode = \"orbit\"",
        Period::Days7.word()
    );
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(settings.position, Position::default());
    assert_eq!(settings.period, Period::Days7);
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
    assert!(!settings.drag_hint_seen);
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
fn partial_price_missing_fields_are_unset() {
    let settings = Settings::from_toml("[prices.\"m\"]\ninput = 1.0").unwrap();
    assert_eq!(
        settings.prices["m"],
        ModelPrice {
            input: 1.0,
            ..Default::default()
        }
        .into()
    );
}

#[test]
fn price_with_wrong_type_is_error() {
    assert!(Settings::from_toml("[prices.\"m\"]\ninput = \"abc\"").is_err());
}

#[test]
fn a_long_context_tier_without_a_threshold_is_error() {
    let text = "[prices.\"m\"]\ninput = 1.0\n\n[prices.\"m\".long_context]\ninput = 3.0\n";
    let error = Settings::from_toml(text).expect_err("a tier needs its threshold");
    assert!(error.to_string().contains("above_prompt_tokens"), "{error}");
}

#[test]
fn free_placement_without_y_falls_back_to_the_default_position() {
    let settings = Settings::from_toml("[position.placement]\nmode = \"free\"\nx = 1").unwrap();
    assert_eq!(settings.position, Position::default());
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
    assert_eq!(
        settings.prices["m"],
        ModelPrice {
            input: 1.0,
            ..Default::default()
        }
        .into()
    );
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
            ("a".to_string(), price(1.0, 2.0, 3.0, 4.0, 5.0).into()),
            ("b".to_string(), price(0.25, 0.5, 0.0, 0.0, 0.0).into()),
            ("c".to_string(), price(0.0, 0.0, 0.0, 0.125, 0.25).into()),
        ]),
        session_filters: vec!["custom-one".to_string(), "custom-two".to_string()],
        share_rings: ShareRings::Tokens,
        share_period: SharePeriod::Month,
        ring_cache_reads: CacheReads::Skipped,
        period: Period::Days30,
        limit_ring: LimitRingMode::Both,
        limits_from: LimitsFrom::MostSpent,
        outer_ring: OuterRing::FiveHour,
        share_window: ShareWindow::FiveHour,
        time_mark: TimeMark::Off,
        show_speed: true,
        drag_hint_seen: true,
        island_speed_mode: IslandSpeedMode::Combined,
        island_speed_window: SpeedWindow::S30,
        row_speed_window: SpeedWindow::M2,
        island_size: Some(IslandSize::P125),
        check_updates: UpdateCheck::Off,
        update_channel: UpdateChannel::Prerelease,
        font: None,
        ring_style: None,
        limit_colors: None,
        overrun_color: Some(magic_island_shared::color::Rgb::from_hex("#0A84FF").unwrap()),
        panel_limits: HiddenLimits::default(),
        ..Default::default()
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
    assert!(!text.contains("cache_write_5m"), "{text}");
    assert!(!text.contains("cache_write_1h"), "{text}");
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
    assert_eq!(
        settings.prices["my-model"],
        ModelPrice {
            input: 1.0,
            output: 2.0,
            cache_read: Some(0.1),
            ..Default::default()
        }
        .into()
    );
}

#[test]
fn with_position_keeps_keys_this_version_does_not_know() {
    let text = with_position("start_hidden = true\n", &moved()).expect("unknown keys load fine");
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
fn with_position_replaces_a_position_of_the_wrong_type() {
    let text = with_position("position = 5", &moved()).unwrap();
    assert_eq!(Settings::from_toml(&text).unwrap().position, moved());
}
