use super::*;

#[test]
fn the_update_check_is_every_three_hours_unless_the_file_changes_it() {
    assert_eq!(Settings::default().check_updates, UpdateCheck::ThreeHours);
    assert_eq!(
        Settings::from_toml("").unwrap().check_updates,
        UpdateCheck::ThreeHours
    );
    let off = Settings::from_toml("check_updates = \"off\"").unwrap();
    assert_eq!(off.check_updates, UpdateCheck::Off);
}

#[test]
fn a_stored_update_check_word_reads_as_its_choice_and_unknown_as_the_default() {
    let cases = [
        ("off", UpdateCheck::Off),
        ("1h", UpdateCheck::Hour),
        ("3h", UpdateCheck::ThreeHours),
        ("6h", UpdateCheck::SixHours),
        ("24h", UpdateCheck::Day),
        ("on", UpdateCheck::ThreeHours),
        ("sometimes", UpdateCheck::ThreeHours),
    ];
    for (word, expected) in cases {
        let settings = Settings::from_toml(&format!("check_updates = \"{word}\""))
            .expect("an update check word must not break the file");
        assert_eq!(settings.check_updates, expected, "{word}");
    }
}

#[test]
fn the_update_check_round_trips_through_its_stored_key() {
    for (word, choice) in [
        ("off", UpdateCheck::Off),
        ("1h", UpdateCheck::Hour),
        ("3h", UpdateCheck::ThreeHours),
        ("6h", UpdateCheck::SixHours),
        ("24h", UpdateCheck::Day),
    ] {
        let text = with_choice_index(
            &Settings::default().to_toml(),
            &CHECK_UPDATES,
            choice.index(),
        )
        .expect("a valid settings file takes the update check");
        assert!(
            text.contains(&format!("check_updates = \"{word}\"")),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap().check_updates, choice);
    }
}

#[test]
fn the_update_channel_is_stable_unless_the_file_picks_pre_release() {
    assert_eq!(Settings::default().update_channel, UpdateChannel::Stable);
    let cases = [
        ("", UpdateChannel::Stable),
        ("update_channel = \"prerelease\"", UpdateChannel::Prerelease),
        ("update_channel = \"sometimes\"", UpdateChannel::Stable),
    ];
    for (text, expected) in cases {
        let settings = Settings::from_toml(text).expect("the channel never breaks the file");
        assert_eq!(settings.update_channel, expected, "{text}");
    }
}

#[test]
fn the_update_channel_round_trips_through_its_stored_key() {
    for (word, choice) in [
        ("stable", UpdateChannel::Stable),
        ("prerelease", UpdateChannel::Prerelease),
    ] {
        let text = with_choice_index(
            &Settings::default().to_toml(),
            &UPDATE_CHANNEL,
            choice.index(),
        )
        .expect("a valid settings file takes the update channel");
        assert!(
            text.contains(&format!("update_channel = \"{word}\"")),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap().update_channel, choice);
    }
}
