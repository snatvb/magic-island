use super::*;
use magic_island_shared::color::Rgb;

fn hex(text: &str) -> Rgb {
    Rgb::from_hex(text).unwrap()
}

fn palette(hexes: [&str; 8]) -> LimitPalette {
    let [
        outer_calm,
        inner_calm,
        on_pace,
        little_left,
        over_pace,
        almost_out,
        track,
        mark,
    ] = hexes.map(hex);
    LimitPalette {
        outer_calm,
        inner_calm,
        on_pace,
        little_left,
        over_pace,
        almost_out,
        track,
        mark,
        overrun: DEFAULT_OVERRUN_COLOR,
    }
}

fn colors(hexes: [&str; 4]) -> LimitColors {
    let [on_pace, little_left, over_pace, almost_out] = hexes.map(hex);
    LimitColors {
        on_pace,
        little_left,
        over_pace,
        almost_out,
    }
}

#[test]
fn limit_palette_gives_the_listed_colors_for_each_style() {
    let custom = colors(["#112233", "#445566", "#778899", "#AABBCC"]);
    let default = [
        "#FFFFFF", "#98989F", "#30D158", "#FFD60A", "#FF9F0A", "#FF453A", "#2C2C2E", "#F2F2F7",
    ];
    let calm = [
        "#98989F", "#636366", "#98989F", "#98989F", "#98989F", "#FF453A", "#1C1C1E", "#FFFFFF",
    ];
    let custom_palette = [
        "#FFFFFF", "#98989F", "#112233", "#445566", "#778899", "#AABBCC", "#2C2C2E", "#F2F2F7",
    ];
    let cases = [
        (limit_palette(RingStyle::Default, None), palette(default)),
        (limit_palette(RingStyle::Calm, None), palette(calm)),
        (
            limit_palette(RingStyle::Custom, Some(&custom)),
            palette(custom_palette),
        ),
        (limit_palette(RingStyle::Custom, None), palette(default)),
    ];
    for (actual, expected) in cases {
        assert_eq!(actual, expected);
    }
}

#[test]
fn ring_style_reads_its_word_and_absent_or_unknown_reads_as_none() {
    let cases: [(&str, Option<RingStyle>); 4] = [
        ("ring_style = \"calm\"\n", Some(RingStyle::Calm)),
        ("ring_style = \"custom\"\n", Some(RingStyle::Custom)),
        ("show_speed = true\n", None),
        ("ring_style = \"neon\"\n", None),
    ];
    for (text, expected) in cases {
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(settings.ring_style, expected, "{text}");
    }
}

#[test]
fn limit_colors_read_from_the_file_and_round_trip() {
    let text = "limit_colors = { on_pace = \"#112233\", little_left = \"#445566\", over_pace = \"#778899\", almost_out = \"#AABBCC\" }\n";
    let expected = colors(["#112233", "#445566", "#778899", "#AABBCC"]);
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(settings.limit_colors, Some(expected));
    let written = settings.to_toml();
    assert_eq!(
        Settings::from_toml(&written).unwrap().limit_colors,
        Some(expected)
    );
}

#[test]
fn limit_colors_read_each_table_on_its_own_and_fall_back_slot_by_slot() {
    let mint = DEFAULT_LIMIT_COLORS.on_pace;
    let yellow = DEFAULT_LIMIT_COLORS.little_left;
    let orange = DEFAULT_LIMIT_COLORS.over_pace;
    let red = DEFAULT_LIMIT_COLORS.almost_out;
    let cases: [(&str, Option<LimitColors>); 10] = [
        ("show_speed = true\n", None),
        (
            "[limit_colors]\non_pace = \"#112233\"\nlittle_left = \"#445566\"\nover_pace = \"#778899\"\nalmost_out = \"#AABBCC\"\n",
            Some(colors(["#112233", "#445566", "#778899", "#AABBCC"])),
        ),
        (
            "[limit_colors]\non_pace = \"#112233\"\n",
            Some(LimitColors {
                on_pace: hex("#112233"),
                little_left: yellow,
                over_pace: orange,
                almost_out: red,
            }),
        ),
        (
            "[limit_colors]\non_pace = \"#112233\"\nlittle_left = \"#445566\"\nover_pace = \"nope\"\nalmost_out = \"#AABBCC\"\n",
            Some(LimitColors {
                on_pace: hex("#112233"),
                little_left: hex("#445566"),
                over_pace: orange,
                almost_out: hex("#AABBCC"),
            }),
        ),
        ("limit_colors = 5\n", None),
        (
            "[ring_colors]\nouter_on_pace = \"#112233\"\nouter_over_pace = \"#445566\"\ninner_on_pace = \"#778899\"\ninner_over_pace = \"#AABBCC\"\n",
            Some(LimitColors {
                on_pace: hex("#112233"),
                little_left: yellow,
                over_pace: hex("#445566"),
                almost_out: red,
            }),
        ),
        (
            "[ring_colors]\nouter_over_pace = \"#445566\"\n",
            Some(LimitColors {
                on_pace: mint,
                little_left: yellow,
                over_pace: hex("#445566"),
                almost_out: red,
            }),
        ),
        (
            "[ring_colors]\nouter_on_pace = \"#112233\"\nouter_over_pace = \"#445566\"\n\n[limit_colors]\non_pace = \"#0A84FF\"\n",
            Some(LimitColors {
                on_pace: hex("#0A84FF"),
                little_left: yellow,
                over_pace: orange,
                almost_out: red,
            }),
        ),
        ("ring_colors = \"x\"\n", None),
        (
            "limit_colors = 5\n\n[ring_colors]\nouter_on_pace = \"#112233\"\n",
            Some(LimitColors {
                on_pace: hex("#112233"),
                little_left: yellow,
                over_pace: orange,
                almost_out: red,
            }),
        ),
    ];
    for (text, expected) in cases {
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(settings.limit_colors, expected, "{text}");
    }
}

#[test]
fn with_rings_writes_the_limit_colors_and_keeps_everything_else() {
    let text = "zebra = 1\nisland_size = \"125%\"\n\n[ring_colors]\nouter_on_pace = \"#112233\"\n";
    let given = colors(["#112233", "#445566", "#778899", "#AABBCC"]);
    let settings = Settings {
        ring_style: Some(RingStyle::Custom),
        limit_colors: Some(given),
        ..Settings::default()
    };
    let written = with_rings(text, &settings).expect("a valid file writes");
    assert!(written.contains("ring_style = \"custom\""), "{written}");
    assert!(written.contains("on_pace = \"#112233\""), "{written}");
    assert!(written.contains("almost_out = \"#AABBCC\""), "{written}");
    assert!(!written.contains("ring_colors"), "{written}");
    assert!(written.contains("zebra = 1"), "{written}");
    assert!(written.contains("island_size = \"125%\""), "{written}");
    assert_eq!(
        Settings::from_toml(&written).unwrap().limit_colors,
        Some(given)
    );
}

#[test]
fn with_rings_for_calm_drops_the_legacy_table_and_writes_no_colors() {
    let text = "zebra = 1\n\n[ring_colors]\nouter_on_pace = \"#112233\"\n";
    let settings = Settings {
        ring_style: Some(RingStyle::Calm),
        ..Settings::default()
    };
    let written = with_rings(text, &settings).expect("a valid file writes");
    assert!(written.contains("ring_style = \"calm\""), "{written}");
    assert!(!written.contains("ring_colors"), "{written}");
    assert!(!written.contains("limit_colors"), "{written}");
    assert!(written.contains("zebra = 1"), "{written}");
}
