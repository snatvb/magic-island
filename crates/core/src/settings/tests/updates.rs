use super::*;

#[test]
fn the_update_check_is_on_unless_the_file_turns_it_off() {
    assert_eq!(Settings::default().check_updates, UpdateCheck::On);
    assert_eq!(
        Settings::from_toml("").unwrap().check_updates,
        UpdateCheck::On
    );
    let off = Settings::from_toml("check_updates = \"off\"").unwrap();
    assert_eq!(off.check_updates, UpdateCheck::Off);
}

#[test]
fn an_unknown_update_check_word_reads_as_on() {
    let settings = Settings::from_toml("check_updates = \"sometimes\"")
        .expect("an unknown word must not break the file");
    assert_eq!(settings.check_updates, UpdateCheck::On);
}

#[test]
fn the_update_check_round_trips_through_its_stored_key() {
    for (word, choice) in [("off", UpdateCheck::Off), ("on", UpdateCheck::On)] {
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
