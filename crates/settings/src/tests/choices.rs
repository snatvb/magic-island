use super::*;
use magic_island_domain::session::Provider;

#[test]
fn the_ring_and_period_choices_take_their_segment_indices() {
    assert_eq!(ShareRings::Off.index(), 0);
    assert_eq!(ShareRings::Money.index(), 1);
    assert_eq!(ShareRings::Tokens.index(), 2);
    for (index, rings) in [
        (0u8, ShareRings::Off),
        (1, ShareRings::Money),
        (2, ShareRings::Tokens),
    ] {
        assert_eq!(
            ShareRings::from_index_or(index, ShareRings::default()),
            rings,
            "index {index}"
        );
    }
    for index in [3, 9, u8::MAX] {
        assert_eq!(
            ShareRings::from_index_or(index, ShareRings::default()),
            ShareRings::Money,
            "index {index}"
        );
    }
    assert_eq!(SharePeriod::Today.index(), 0);
    assert_eq!(SharePeriod::Week.index(), 1);
    assert_eq!(SharePeriod::Month.index(), 2);
    for (index, period) in [
        (0u8, SharePeriod::Today),
        (1, SharePeriod::Week),
        (2, SharePeriod::Month),
    ] {
        assert_eq!(
            SharePeriod::from_index_or(index, SharePeriod::default()),
            period,
            "index {index}"
        );
    }
    for index in [3, 9, u8::MAX] {
        assert_eq!(
            SharePeriod::from_index_or(index, SharePeriod::default()),
            SharePeriod::Week,
            "index {index}"
        );
    }
}

#[test]
fn the_limit_ring_controls_take_their_segment_indices() {
    assert_eq!(LimitRingMode::Both.index(), 0);
    assert_eq!(LimitRingMode::FiveHour.index(), 1);
    assert_eq!(LimitRingMode::Week.index(), 2);
    assert_eq!(LimitRingMode::Fuller.index(), 3);
    assert_eq!(LimitRingMode::Off.index(), 4);
    for (index, mode) in [
        (0u8, LimitRingMode::Both),
        (1, LimitRingMode::FiveHour),
        (2, LimitRingMode::Week),
        (3, LimitRingMode::Fuller),
        (4, LimitRingMode::Off),
    ] {
        assert_eq!(
            LimitRingMode::from_index_or(index, LimitRingMode::default()),
            mode,
            "index {index}"
        );
    }
    for index in [5, 9, u8::MAX] {
        assert_eq!(
            LimitRingMode::from_index_or(index, LimitRingMode::default()),
            LimitRingMode::Both,
            "index {index}"
        );
    }
    assert_eq!(OuterRing::FiveHour.index(), 0);
    assert_eq!(OuterRing::Week.index(), 1);
    assert_eq!(
        OuterRing::from_index_or(0, OuterRing::default()),
        OuterRing::FiveHour
    );
    assert_eq!(
        OuterRing::from_index_or(1, OuterRing::default()),
        OuterRing::Week
    );
    for index in [2, 9, u8::MAX] {
        assert_eq!(
            OuterRing::from_index_or(index, OuterRing::default()),
            OuterRing::FiveHour,
            "index {index}"
        );
    }
}

fn choice_shape<C: Choice>(name: &str) {
    assert_eq!(C::ALL.len(), C::LABELS.len(), "{name}");
    let words = C::ALL
        .iter()
        .map(|choice| choice.word())
        .collect::<Vec<&str>>();
    let unique = words
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<&str>>()
        .len();
    assert_eq!(unique, words.len(), "{name} words repeat: {words:?}");
}

#[test]
fn every_choice_offers_a_label_per_option_and_words_do_not_repeat() {
    choice_shape::<ShareRings>("share_rings");
    choice_shape::<SharePeriod>("share_period");
    choice_shape::<LimitRingMode>("limit_ring");
    choice_shape::<LimitsFrom>("limits_from");
    choice_shape::<OuterRing>("outer_ring");
    choice_shape::<ShareWindow>("share_window");
    choice_shape::<TimeMark>("time_mark");
    choice_shape::<IslandSpeedMode>("island_speed_mode");
    choice_shape::<SpeedWindow>("speed_window");
    choice_shape::<IslandSize>("island_size");
    choice_shape::<Period>("period");
    assert_eq!(
        labels::<ShareRings>(),
        ["Off", "$", "Tokens"].map(str::to_string)
    );
    assert_eq!(
        labels::<SharePeriod>(),
        ["Today", "7 days", "30 days"].map(str::to_string)
    );
    assert_eq!(
        labels::<LimitRingMode>(),
        ["Both", "5 h", "Week", "Fuller", "Off"].map(str::to_string)
    );
    assert_eq!(
        labels::<LimitsFrom>(),
        ["Most spent", "Claude", "OpenCode", "Codex"].map(str::to_string)
    );
    assert_eq!(labels::<OuterRing>(), ["5 h", "Week"].map(str::to_string));
    assert_eq!(
        labels::<ShareWindow>(),
        ["5 h", "Week", "Off"].map(str::to_string)
    );
    assert_eq!(
        labels::<TimeMark>(),
        ["Off", "Tint", "On"].map(str::to_string)
    );
    assert_eq!(
        labels::<IslandSpeedMode>(),
        ["Throughput", "Combined"].map(str::to_string)
    );
    assert_eq!(
        labels::<Period>(),
        ["Today", "Last 24 hours", "7 days", "30 days"].map(str::to_string)
    );
    assert_eq!(
        labels::<SpeedWindow>(),
        ["5 s", "15 s", "30 s", "60 s", "2 m", "5 m"].map(str::to_string)
    );
}

#[test]
fn every_stored_default_is_the_default_of_its_choice() {
    let settings = Settings::default();
    assert_eq!(settings.share_rings, ShareRings::default());
    assert_eq!(settings.share_period, SharePeriod::default());
    assert_eq!(settings.limit_ring, LimitRingMode::default());
    assert_eq!(settings.share_window, ShareWindow::default());
    assert_eq!(ShareWindow::default(), ShareWindow::Off);
    assert_eq!(settings.limits_from, LimitsFrom::default());
    assert_eq!(settings.outer_ring, OuterRing::default());
    assert_eq!(settings.time_mark, TimeMark::default());
    assert_eq!(settings.island_speed_mode, IslandSpeedMode::default());
    assert_eq!(settings.island_speed_window, ISLAND_SPEED_DEFAULT);
    assert_eq!(settings.row_speed_window, ROW_SPEED_DEFAULT);
    assert_eq!(settings.period, Period::Today);
}

#[test]
fn a_refresh_wakes_the_data_loop_and_redraws_by_its_group() {
    assert!(!Refresh::Redraw.wakes_data());
    assert!(Refresh::Redraw.redraws());
    assert!(Refresh::Rebuild.wakes_data());
    assert!(!Refresh::Rebuild.redraws());
    assert!(Refresh::RedrawAndRebuild.wakes_data());
    assert!(Refresh::RedrawAndRebuild.redraws());
}

#[test]
fn with_choice_index_writes_the_word_and_drops_the_retired_key() {
    let text = "pill_speed_window = \"30s\"\nshow_speed = true\n";
    let saved = with_choice_index(text, &ISLAND_SPEED_WINDOW, SpeedWindow::S15.index())
        .expect("the choice saves");
    assert!(saved.contains("island_speed_window = \"15s\""), "{saved}");
    assert!(!saved.contains("pill_speed_window"), "{saved}");
    let read = Settings::from_toml(&saved).unwrap();
    assert_eq!(read.island_speed_window, SpeedWindow::S15);
    assert!(read.show_speed);
}

#[test]
fn with_choice_index_keeps_the_keys_and_tables_this_version_does_not_know() {
    let text = "start_hidden = true\nshow_speed = true\n[position]\nmonitor = \"DISPLAY2\"\n[prices.\"hand-model\"]\ninput = 0.5\n";
    let saved = with_choice_index(text, &LIMIT_RING, LimitRingMode::Week.index())
        .expect("a valid file takes the choice");
    assert!(saved.contains("start_hidden = true"), "{saved}");
    assert!(saved.contains("limit_ring = \"week\""), "{saved}");
    let settings = Settings::from_toml(&saved).unwrap();
    assert_eq!(settings.limit_ring, LimitRingMode::Week);
    assert!(settings.show_speed);
    assert_eq!(
        settings.prices["hand-model"],
        ModelPrice {
            input: 0.5,
            ..Default::default()
        }
        .into()
    );
}

#[test]
fn with_choice_index_refuses_a_bad_index_and_a_bad_file() {
    assert_eq!(
        with_choice_index("", &LIMIT_RING, LimitRingMode::ALL.len() as u8),
        None
    );
    assert_eq!(
        with_choice_index(
            "session_filters = 5\n",
            &LIMIT_RING,
            LimitRingMode::Week.index()
        ),
        None
    );
}

#[test]
fn every_registered_choice_writes_each_word_under_its_key() {
    for choice in CHOICES {
        let mut index = 0u8;
        while let Some(word) = choice.word_at(index) {
            let text = with_choice_index("", *choice, index).unwrap();
            assert!(
                text.contains(&format!("{} = \"{word}\"", choice.key())),
                "{text}"
            );
            index += 1;
        }
        assert_eq!(with_choice_index("", *choice, index), None);
    }
}

#[test]
fn every_limit_ring_mode_round_trips_as_a_lowercase_word() {
    for (word, mode) in [
        ("both", LimitRingMode::Both),
        ("five_hour", LimitRingMode::FiveHour),
        ("week", LimitRingMode::Week),
        ("fuller", LimitRingMode::Fuller),
        ("off", LimitRingMode::Off),
    ] {
        let settings = Settings {
            limit_ring: mode,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(text.contains(&format!("limit_ring = \"{word}\"")), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().limit_ring, mode);
    }
}

#[test]
fn every_limits_from_choice_round_trips_as_a_word() {
    for (word, source) in [
        ("most_spent", LimitsFrom::MostSpent),
        ("claude", LimitsFrom::Agent(Provider::Claude)),
        ("opencode", LimitsFrom::Agent(Provider::OpenCode)),
        ("codex", LimitsFrom::Agent(Provider::Codex)),
    ] {
        let settings = Settings {
            limits_from: source,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(
            text.contains(&format!("limits_from = \"{word}\"")),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap().limits_from, source);
    }
}

#[test]
fn the_limits_source_offers_most_spent_then_every_provider() {
    let offered: Vec<Option<Provider>> = LimitsFrom::ALL
        .iter()
        .map(|source| source.provider())
        .collect();
    let expected: Vec<Option<Provider>> = std::iter::once(None)
        .chain(Provider::ALL.map(Some))
        .collect();
    assert_eq!(offered, expected);
}

#[test]
fn every_outer_ring_choice_round_trips_as_a_lowercase_word() {
    for (word, outer) in [
        ("five_hour", OuterRing::FiveHour),
        ("week", OuterRing::Week),
    ] {
        let settings = Settings {
            outer_ring: outer,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(text.contains(&format!("outer_ring = \"{word}\"")), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().outer_ring, outer);
    }
}

#[test]
fn the_time_mark_defaults_to_tint_and_round_trips_as_a_lowercase_word() {
    assert_eq!(Settings::default().time_mark, TimeMark::Tint);
    for (word, mark) in [
        ("off", TimeMark::Off),
        ("tint", TimeMark::Tint),
        ("on", TimeMark::On),
    ] {
        let settings = Settings {
            time_mark: mark,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(text.contains(&format!("time_mark = \"{word}\"")), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().time_mark, mark);
    }
}

#[test]
fn an_off_time_mark_survives_the_file_and_an_unknown_word_reads_tint() {
    let saved = Settings::from_toml("session_filters = []\ntime_mark = \"off\"\n").unwrap();
    assert_eq!(saved.time_mark, TimeMark::Off);
    let broken = Settings::from_toml("session_filters = []\ntime_mark = \"banana\"\n").unwrap();
    assert_eq!(broken.time_mark, TimeMark::Tint);
}

#[test]
fn a_file_without_the_ring_keys_reads_both_and_five_hour() {
    let old = "session_filters = [\"-x-\"]\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"m\"]\ninput = 1.0\n";
    let settings = Settings::from_toml(old).expect("a file written before the ring keys loads");
    assert_eq!(settings.limit_ring, LimitRingMode::Both);
    assert_eq!(settings.outer_ring, OuterRing::FiveHour);
    let empty = Settings::from_toml("").unwrap();
    assert_eq!(empty.limit_ring, LimitRingMode::Both);
    assert_eq!(empty.outer_ring, OuterRing::FiveHour);
    assert_eq!(empty.limits_from, LimitsFrom::MostSpent);
}

#[test]
fn an_unknown_ring_word_or_type_reads_the_default_without_breaking_the_file() {
    let text = "limit_ring = \"spiral\"\nouter_ring = 7\nlimits_from = \"gemini\"\n";
    let settings =
        Settings::from_toml(text).expect("an unknown ring value must not break the file");
    assert_eq!(settings.limit_ring, LimitRingMode::Both);
    assert_eq!(settings.outer_ring, OuterRing::FiveHour);
    assert_eq!(settings.limits_from, LimitsFrom::MostSpent);
}

#[test]
fn every_period_round_trips_as_a_word_through_its_stored_key() {
    for (word, period) in [
        ("today", Period::Today),
        ("24h", Period::Hours24),
        ("7d", Period::Days7),
        ("30d", Period::Days30),
    ] {
        let text = with_choice_index(&Settings::default().to_toml(), &PERIOD, period.index())
            .expect("a valid settings file takes the period");
        assert!(text.contains(&format!("period = \"{word}\"")), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().period, period);
    }
}

#[test]
fn a_capitalised_choice_word_reads_the_default_of_its_key() {
    let settings = Settings::from_toml(
        "share_rings = \"TOKENS\"\nshare_period = \"MONTH\"\nlimit_ring = \"Week\"\nouter_ring = \"Week\"\nisland_speed_mode = \"Combined\"\nisland_speed_window = \"5M\"\nrow_speed_window = \"2M\"\nperiod = \"30D\"\n",
    )
    .expect("a capitalised word must not break the file");
    assert_eq!(settings.share_rings, ShareRings::Money);
    assert_eq!(settings.share_period, SharePeriod::Week);
    assert_eq!(settings.limit_ring, LimitRingMode::Both);
    assert_eq!(settings.outer_ring, OuterRing::FiveHour);
    assert_eq!(settings.island_speed_mode, IslandSpeedMode::Throughput);
    assert_eq!(settings.island_speed_window, SpeedWindow::M1);
    assert_eq!(settings.row_speed_window, SpeedWindow::M5);
    assert_eq!(settings.period, Period::Today);
}

#[test]
fn every_registered_choice_round_trips_each_index_under_its_own_key() {
    for choice in CHOICES {
        let options = u8::try_from(choice.labels().len()).expect("few options");
        for index in 0..options {
            let mut settings = Settings::default();
            assert!(choice.set_index(&mut settings, index), "{}", choice.key());
            let text = settings.to_toml();
            let table: toml::Table = toml::from_str(&text).expect("valid toml");
            assert!(
                table.contains_key(choice.key()),
                "{} not in {text}",
                choice.key()
            );
            let mut read = Settings::from_toml(&text).expect("settings read back");
            assert_eq!(choice.index_in(&mut read), index, "{}", choice.key());
        }
    }
}

#[test]
fn an_index_past_the_options_leaves_the_choice_alone() {
    for choice in CHOICES {
        let mut settings = Settings::default();
        let before = choice.index_in(&mut settings);
        let past = u8::try_from(choice.labels().len()).expect("few options");
        assert!(!choice.set_index(&mut settings, past), "{}", choice.key());
        assert_eq!(choice.index_in(&mut settings), before, "{}", choice.key());
    }
}

#[test]
fn registered_choices_have_distinct_keys_and_find_their_slot() {
    for (slot, choice) in CHOICES.iter().enumerate() {
        assert_eq!(choice_slot(choice.key()), Some(slot), "{}", choice.key());
    }
    assert_eq!(choice_slot("no_such_choice"), None);
}
