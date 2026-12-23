use super::*;

const DEFAULT_TOML: &str = r#"session_filters = ["-t3code-claude-title-"]
share_rings = "money"
share_period = "week"
ring_cache_reads = "counted"
period = "today"
limit_ring = "both"
limits_from = "most_spent"
grok_name = "grok_build"
outer_ring = "five_hour"
share_window = "off"
time_mark = "tint"
show_speed = false
drag_hint_seen = false
island_speed_mode = "throughput"
island_speed_window = "60s"
row_speed_window = "5m"
check_updates = "3h"
update_channel = "stable"
machines_in_island = "all"
machines_in_rows = "all"
machines_in_totals = "all"
machines_in_limits = "all"
machines_look = "groups"
cache_zero_migrated = true

[position.placement]
mode = "snapped"
anchor = "top-center"

[prices]
"#;

fn literal_defaults() -> Settings {
    Settings {
        position: Position {
            monitor: None,
            placement: Placement::Snapped {
                anchor: Anchor::TopCenter,
            },
        },
        prices: BTreeMap::new(),
        session_filters: vec!["-t3code-claude-title-".to_string()],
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
        machines_in_island: CountedMachines::All,
        machines_in_rows: CountedMachines::All,
        machines_in_totals: CountedMachines::All,
        machines_in_limits: CountedMachines::All,
        machines_look: MachinesLook::Groups,
        ..Default::default()
    }
}

#[test]
fn the_empty_file_reads_the_literal_defaults() {
    assert_eq!(Settings::from_toml("").unwrap(), literal_defaults());
}

#[test]
fn the_default_settings_serialize_to_the_captured_text() {
    assert_eq!(Settings::default().to_toml(), DEFAULT_TOML);
}

#[test]
fn a_wrong_kind_or_unknown_choice_word_falls_back_to_its_default_alone() {
    for value in ["\"nonsense\"", "3", "true", "[1]"] {
        let text = format!("share_window = {value}\n");
        let settings = Settings::from_toml(&text).unwrap();
        assert_eq!(settings, Settings::default(), "{text}");
    }
}

#[test]
fn one_bad_choice_does_not_spoil_another() {
    let settings = Settings::from_toml("time_mark = \"off\"\nlimit_ring = \"bogus\"\n").unwrap();
    assert_eq!(
        settings,
        Settings {
            time_mark: TimeMark::Off,
            ..Settings::default()
        }
    );
}

#[test]
fn a_pill_speed_window_word_is_read_as_the_island_speed_window() {
    let settings = Settings::from_toml("pill_speed_window = \"5s\"\n").unwrap();
    assert_eq!(
        settings,
        Settings {
            island_speed_window: SpeedWindow::S5,
            ..Settings::default()
        }
    );
}

#[test]
fn the_island_speed_window_wins_over_the_old_pill_speed_window() {
    let settings =
        Settings::from_toml("pill_speed_window = \"5s\"\nisland_speed_window = \"2m\"\n").unwrap();
    assert_eq!(settings.island_speed_window, SpeedWindow::M2);
}

#[test]
fn a_non_boolean_flag_reads_false_and_the_file_still_loads() {
    let settings = Settings::from_toml("show_speed = \"yes\"\ndrag_hint_seen = 1\n").unwrap();
    assert!(!settings.show_speed);
    assert!(!settings.drag_hint_seen);
}

#[test]
fn bad_optional_fields_read_as_absent_alone() {
    let text = "font = \"\"\nring_style = \"neon\"\nisland_size = \"huge\"\nlimit_colors = 4\noverrun_color = \"pink\"\nposition = 5\n";
    assert_eq!(Settings::from_toml(text).unwrap(), Settings::default());
}
