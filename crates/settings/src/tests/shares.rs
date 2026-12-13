use super::*;

#[test]
fn share_rings_defaults_to_money_over_a_week() {
    assert_eq!(Settings::default().share_rings, ShareRings::Money);
    assert_eq!(Settings::default().share_period, SharePeriod::Week);
    assert_eq!(
        Settings::from_toml("").unwrap().share_rings,
        ShareRings::Money
    );
    assert_eq!(
        Settings::from_toml("session_filters = []\n")
            .unwrap()
            .share_period,
        SharePeriod::Week
    );
}

#[test]
fn share_rings_round_trips_as_a_lowercase_word() {
    for (name, rings) in [
        ("off", ShareRings::Off),
        ("money", ShareRings::Money),
        ("tokens", ShareRings::Tokens),
    ] {
        let settings = Settings {
            share_rings: rings,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(
            text.contains(&format!("share_rings = \"{name}\"")),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap().share_rings, rings);
    }
}

#[test]
fn share_period_round_trips_as_a_lowercase_word() {
    for (name, period) in [
        ("today", SharePeriod::Today),
        ("week", SharePeriod::Week),
        ("month", SharePeriod::Month),
    ] {
        let settings = Settings {
            share_period: period,
            ..Settings::default()
        };
        let text = settings.to_toml();
        assert!(
            text.contains(&format!("share_period = \"{name}\"")),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap().share_period, period);
    }
}

#[test]
fn a_file_written_before_the_share_period_key_still_reads_its_period() {
    let old = "session_filters = [\"-x-\"]\nshare_rings = \"month\"\n[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[prices.\"m\"]\ninput = 1.0\n";
    let settings =
        Settings::from_toml(old).expect("a file with a period word in share_rings must load");
    assert_eq!(settings.share_rings, ShareRings::Money);
    assert_eq!(settings.share_period, SharePeriod::Month);
    assert_eq!(settings.session_filters, vec!["-x-"]);
    assert_eq!(
        settings.position.monitor,
        Some("\\\\.\\DISPLAY2".to_string())
    );
    assert_eq!(
        settings.prices["m"],
        ModelPrice {
            input: 1.0,
            ..Default::default()
        }
        .into()
    );
    for (word, period) in [
        ("today", SharePeriod::Today),
        ("week", SharePeriod::Week),
        ("month", SharePeriod::Month),
    ] {
        let text = format!("share_rings = \"{word}\"\n");
        let migrated = Settings::from_toml(&text).unwrap();
        assert_eq!(migrated.share_rings, ShareRings::Money, "{text}");
        assert_eq!(migrated.share_period, period, "{text}");
    }
}

#[test]
fn the_share_period_key_wins_over_a_period_word_in_share_rings() {
    let migrated =
        Settings::from_toml("share_rings = \"today\"\nshare_period = \"month\"\n").unwrap();
    assert_eq!(migrated.share_rings, ShareRings::Money);
    assert_eq!(migrated.share_period, SharePeriod::Month);
}

#[test]
fn off_keeps_its_saved_period_and_an_absent_one_defaults_to_the_week() {
    let off = Settings::from_toml("share_rings = \"off\"\n").unwrap();
    assert_eq!(off.share_rings, ShareRings::Off);
    assert_eq!(off.share_period, SharePeriod::Week);
    let kept = Settings::from_toml("share_rings = \"off\"\nshare_period = \"today\"\n").unwrap();
    assert_eq!(kept.share_period, SharePeriod::Today);
}

#[test]
fn an_unknown_share_rings_value_falls_back_to_the_default() {
    for value in ["\"fortnight\"", "5", "true", "{ a = 1 }"] {
        let text = format!("share_rings = {value}\nsession_filters = [\"-x-\"]\n");
        let settings =
            Settings::from_toml(&text).unwrap_or_else(|error| panic!("{text} must load: {error}"));
        assert_eq!(settings.share_rings, ShareRings::Money, "{text}");
        assert_eq!(settings.share_period, SharePeriod::Week, "{text}");
        assert_eq!(settings.session_filters, vec!["-x-"], "{text}");
    }
}

#[test]
fn an_unknown_share_period_falls_back_to_the_week() {
    for value in ["\"fortnight\"", "5", "true", "[1]"] {
        let text = format!("share_rings = \"tokens\"\nshare_period = {value}\n");
        let settings =
            Settings::from_toml(&text).unwrap_or_else(|error| panic!("{text} must load: {error}"));
        assert_eq!(settings.share_rings, ShareRings::Tokens, "{text}");
        assert_eq!(settings.share_period, SharePeriod::Week, "{text}");
    }
}
