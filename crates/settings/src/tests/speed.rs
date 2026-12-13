use super::*;

#[test]
fn the_speed_windows_default_to_60s_for_the_island_and_5m_for_the_rows() {
    assert_eq!(Settings::default().island_speed_window, SpeedWindow::M1);
    assert_eq!(Settings::default().row_speed_window, SpeedWindow::M5);
    assert_eq!(
        Settings::from_toml("").unwrap().island_speed_window,
        SpeedWindow::M1
    );
    assert_eq!(
        Settings::from_toml("").unwrap().row_speed_window,
        SpeedWindow::M5
    );
}

#[test]
fn every_speed_window_round_trips_as_its_word() {
    for (word, window) in [
        ("5s", SpeedWindow::S5),
        ("15s", SpeedWindow::S15),
        ("30s", SpeedWindow::S30),
        ("60s", SpeedWindow::M1),
        ("2m", SpeedWindow::M2),
        ("5m", SpeedWindow::M5),
    ] {
        let settings = Settings {
            island_speed_window: window,
            row_speed_window: window,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(
            text.contains(&format!("island_speed_window = \"{word}\"")),
            "{text}"
        );
        assert!(
            text.contains(&format!("row_speed_window = \"{word}\"")),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap(), settings, "{word}");
    }
}

#[test]
fn the_five_second_window_round_trips_as_5s() {
    let settings = Settings {
        island_speed_window: SpeedWindow::S5,
        row_speed_window: SpeedWindow::S5,
        ..Settings::default()
    };
    let text = settings.to_toml();
    assert!(text.contains("island_speed_window = \"5s\""), "{text}");
    assert!(text.contains("row_speed_window = \"5s\""), "{text}");
    assert_eq!(Settings::from_toml(&text).unwrap(), settings);
}

#[test]
fn the_speed_window_controls_take_their_segment_indices() {
    for (index, word, window) in [
        (0u8, "5s", SpeedWindow::S5),
        (1, "15s", SpeedWindow::S15),
        (2, "30s", SpeedWindow::S30),
        (3, "60s", SpeedWindow::M1),
        (4, "2m", SpeedWindow::M2),
        (5, "5m", SpeedWindow::M5),
    ] {
        assert_eq!(window.index(), index, "{word}");
        assert_eq!(
            SpeedWindow::from_index_or(index, ISLAND_SPEED_DEFAULT),
            window,
            "{word}"
        );
        assert_eq!(SpeedWindow::of_word(word), Some(window), "{word}");
        let text = format!("island_speed_window = \"{word}\"\n");
        let settings =
            Settings::from_toml(&text).unwrap_or_else(|error| panic!("{text} must load: {error}"));
        assert_eq!(settings.island_speed_window, window, "{word}");
    }
}

#[test]
fn an_unknown_speed_window_index_falls_back_to_the_default_of_its_own_window() {
    for index in [6, 9, u8::MAX] {
        assert_eq!(
            SpeedWindow::from_index_or(index, ISLAND_SPEED_DEFAULT),
            SpeedWindow::M1,
            "island index {index}"
        );
        assert_eq!(
            SpeedWindow::from_index_or(index, ROW_SPEED_DEFAULT),
            SpeedWindow::M5,
            "row index {index}"
        );
    }
}

#[test]
fn an_unknown_speed_window_word_or_type_reads_the_default_without_breaking_the_file() {
    let settings = Settings::from_toml(
        "island_speed_window = \"week\"\nrow_speed_window = 5\nshow_speed = true\n",
    )
    .expect("an unknown speed window value must not break the file");
    assert_eq!(settings.island_speed_window, SpeedWindow::M1);
    assert_eq!(settings.row_speed_window, SpeedWindow::M5);
    assert!(settings.show_speed);
}

#[test]
fn saving_a_speed_window_keeps_the_prices_the_position_and_the_other_window() {
    let saved = with_choice_index(
        &sample().to_toml(),
        &ISLAND_SPEED_WINDOW,
        SpeedWindow::S15.index(),
    )
    .expect("an island window must be savable over the sample file");
    let settings = Settings::from_toml(&saved).unwrap();
    assert_eq!(settings.island_speed_window, SpeedWindow::S15);
    assert_eq!(settings.row_speed_window, SpeedWindow::M5);
    assert_eq!(settings.prices, sample().prices);
    assert_eq!(settings.position, sample().position);
    let saved = with_choice_index(&saved, &ROW_SPEED_WINDOW, SpeedWindow::M2.index())
        .expect("a row window must be savable");
    let settings = Settings::from_toml(&saved).unwrap();
    assert_eq!(settings.island_speed_window, SpeedWindow::S15);
    assert_eq!(settings.row_speed_window, SpeedWindow::M2);
    assert_eq!(settings.prices, sample().prices);
    assert_eq!(settings.position, sample().position);
    assert_eq!(saved.matches("island_speed_window").count(), 1, "{saved}");
    assert_eq!(saved.matches("row_speed_window").count(), 1, "{saved}");
}

#[test]
fn an_old_file_with_only_the_pill_speed_window_key_reads_it() {
    let settings = Settings::from_toml("session_filters = []\npill_speed_window = \"15s\"\n")
        .expect("a file written before the rename must load");
    assert_eq!(settings.island_speed_window, SpeedWindow::S15);
}

#[test]
fn the_island_speed_window_key_wins_over_the_old_pill_key() {
    let settings = Settings::from_toml(
        "session_filters = []\npill_speed_window = \"15s\"\nisland_speed_window = \"2m\"\n",
    )
    .expect("a file carrying both keys must load");
    assert_eq!(settings.island_speed_window, SpeedWindow::M2);
}

#[test]
fn a_broken_island_speed_window_falls_back_to_the_valid_old_pill_key() {
    for broken in ["\"7s\"", "5"] {
        let text = format!("pill_speed_window = \"15s\"\nisland_speed_window = {broken}\n");
        let settings =
            Settings::from_toml(&text).unwrap_or_else(|error| panic!("{text} must load: {error}"));
        assert_eq!(
            settings.island_speed_window,
            SpeedWindow::S15,
            "a broken island_speed_window = {broken} must not bury the valid old key"
        );
    }
}

#[test]
fn saving_the_island_speed_window_writes_the_new_key_and_drops_the_old_one() {
    let old = sample().to_toml().replace(
        "island_speed_window = \"60s\"",
        "pill_speed_window = \"30s\"",
    );
    assert!(old.contains("pill_speed_window"), "{old}");
    let saved = with_choice_index(&old, &ISLAND_SPEED_WINDOW, SpeedWindow::S15.index())
        .expect("a valid file has a rewrite");
    assert!(saved.contains("island_speed_window = \"15s\""), "{saved}");
    assert!(!saved.contains("pill_speed_window"), "{saved}");
    assert_eq!(saved.matches("island_speed_window").count(), 1, "{saved}");
    let settings = Settings::from_toml(&saved).unwrap();
    assert_eq!(
        settings,
        Settings {
            island_speed_window: SpeedWindow::S15,
            ..sample()
        }
    );
}

#[test]
fn the_island_speed_mode_defaults_to_throughput() {
    assert_eq!(
        Settings::default().island_speed_mode,
        IslandSpeedMode::Throughput
    );
    assert_eq!(
        Settings::from_toml("").unwrap().island_speed_mode,
        IslandSpeedMode::Throughput
    );
}

#[test]
fn the_island_speed_mode_round_trips_as_a_word() {
    for (word, mode) in [
        ("throughput", IslandSpeedMode::Throughput),
        ("combined", IslandSpeedMode::Combined),
    ] {
        let text = format!("session_filters = []\nisland_speed_mode = \"{word}\"\n");
        let settings = Settings::from_toml(&text)
            .expect("a saved speed mode word must load without failing the file");
        assert_eq!(settings.island_speed_mode, mode, "{word}");
        let written = Settings {
            island_speed_mode: mode,
            ..Settings::default()
        }
        .to_toml();
        assert!(
            written.contains(&format!("island_speed_mode = \"{word}\"")),
            "{written}"
        );
        assert_eq!(
            Settings::from_toml(&written).unwrap().island_speed_mode,
            mode
        );
    }
}

#[test]
fn an_unknown_speed_mode_word_or_type_reads_the_default_without_breaking_the_file() {
    for value in ["\"velocity\"", "2", "true"] {
        let text = format!("island_speed_mode = {value}\nrow_speed_window = \"30s\"\n");
        let settings = Settings::from_toml(&text)
            .expect("an unknown speed mode value must not break the file");
        assert_eq!(
            settings.island_speed_mode,
            IslandSpeedMode::Throughput,
            "{value}"
        );
        assert_eq!(settings.row_speed_window, SpeedWindow::S30, "{value}");
    }
}

#[test]
fn saving_the_island_speed_mode_writes_one_key_and_keeps_the_other_choices() {
    let saved = with_choice_index(
        &sample().to_toml(),
        &ISLAND_SPEED_MODE,
        IslandSpeedMode::Combined.index(),
    )
    .expect("a speed mode must be savable over the sample file");
    assert!(
        saved.contains("island_speed_mode = \"combined\""),
        "{saved}"
    );
    assert_eq!(saved.matches("island_speed_mode").count(), 1, "{saved}");
    let settings = Settings::from_toml(&saved).unwrap();
    assert_eq!(settings.island_speed_mode, IslandSpeedMode::Combined);
    assert_eq!(settings.island_speed_window, SpeedWindow::M1);
    assert_eq!(settings.row_speed_window, SpeedWindow::M5);
    assert_eq!(settings.prices, sample().prices);
    assert_eq!(settings.position, sample().position);
}

#[test]
fn the_limit_ring_defaults_are_both_and_five_hour() {
    assert_eq!(Settings::default().limit_ring, LimitRingMode::Both);
    assert_eq!(Settings::default().outer_ring, OuterRing::FiveHour);
}

#[test]
fn the_speed_is_off_until_the_file_asks_for_it() {
    assert!(!Settings::default().show_speed);
    assert!(!Settings::from_toml("").unwrap().show_speed);
    assert!(
        Settings::from_toml("show_speed = true\n")
            .unwrap()
            .show_speed
    );
    assert!(
        !Settings::from_toml("show_speed = false\n")
            .unwrap()
            .show_speed
    );
}

#[test]
fn a_speed_setting_of_the_wrong_type_reads_off_without_breaking_the_file() {
    let settings = Settings::from_toml("show_speed = \"on\"\nshare_rings = \"tokens\"\n")
        .expect("a speed value of the wrong type must not break the file");
    assert!(!settings.show_speed);
    assert_eq!(settings.share_rings, ShareRings::Tokens);
    let numeric = Settings::from_toml("show_speed = 1\n").unwrap();
    assert!(!numeric.show_speed);
}

#[test]
fn the_speed_choice_survives_every_other_save() {
    let base = "show_speed = true\nshare_rings = \"tokens\"\n[prices.\"m\"]\ninput = 1.0\n";
    let moved = with_position(base, &Position::default()).expect("position saves");
    assert!(moved.contains("show_speed = true"), "{moved}");
    let rings = with_choice_index(base, &SHARE_RINGS, ShareRings::Money.index())
        .and_then(|text| with_choice_index(&text, &SHARE_PERIOD, SharePeriod::Month.index()))
        .expect("rings save");
    assert!(rings.contains("show_speed = true"), "{rings}");
    let ring = with_choice_index(base, &LIMIT_RING, LimitRingMode::Week.index())
        .expect("the limit ring saves");
    assert!(ring.contains("show_speed = true"), "{ring}");
    let outer = with_choice_index(base, &OUTER_RING, OuterRing::Week.index())
        .expect("the outer ring saves");
    assert!(outer.contains("show_speed = true"), "{outer}");
    for text in [moved, rings, ring, outer] {
        let back = Settings::from_toml(&text).expect("the file stays readable");
        assert!(back.show_speed, "{text}");
        assert_eq!(
            back.prices["m"],
            ModelPrice {
                input: 1.0,
                ..Default::default()
            }
            .into()
        );
    }
}

#[test]
fn with_show_speed_writes_only_its_own_key() {
    let base = "[prices.\"m\"]\ninput = 1.0\n";
    let on = with_show_speed(base, true).expect("the speed choice saves");
    assert!(on.contains("show_speed = true"), "{on}");
    assert!(on.contains("[prices.m]"), "{on}");
    assert!(Settings::from_toml(&on).unwrap().show_speed);
    let off = with_show_speed(&on, false).expect("the speed choice saves again");
    assert!(off.contains("show_speed = false"), "{off}");
    assert_eq!(off.matches("show_speed").count(), 1, "{off}");
    assert!(!Settings::from_toml(&off).unwrap().show_speed);
}

#[test]
fn with_show_speed_refuses_a_half_typed_file() {
    assert!(with_show_speed("session_filters = []\n[prices.other\n", true).is_none());
}
