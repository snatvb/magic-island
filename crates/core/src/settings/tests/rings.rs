use super::*;
use crate::color::Rgb;

fn hex(text: &str) -> Rgb {
    Rgb::from_hex(text).unwrap()
}

fn palette(hexes: [&str; 8]) -> RingPaletteColors {
    let [
        outer_calm,
        inner_calm,
        outer_on_pace,
        outer_over_pace,
        inner_on_pace,
        inner_over_pace,
        track,
        mark,
    ] = hexes.map(hex);
    RingPaletteColors {
        outer_calm,
        inner_calm,
        outer_on_pace,
        outer_over_pace,
        inner_on_pace,
        inner_over_pace,
        track,
        mark,
    }
}

#[test]
fn ring_palette_gives_the_listed_colors_for_each_style() {
    let custom = RingColors {
        outer_on_pace: hex("#112233"),
        outer_over_pace: hex("#445566"),
        inner_on_pace: hex("#778899"),
        inner_over_pace: hex("#AABBCC"),
    };
    let default = [
        "#FFFFFF", "#98989F", "#30D158", "#FF9F0A", "#218E3C", "#AD6C07", "#2C2C2E", "#F2F2F7",
    ];
    let calm = [
        "#98989F", "#636366", "#98989F", "#98989F", "#636366", "#636366", "#1C1C1E", "#FFFFFF",
    ];
    let custom_palette = [
        "#FFFFFF", "#98989F", "#112233", "#445566", "#778899", "#AABBCC", "#2C2C2E", "#F2F2F7",
    ];
    let cases = [
        (ring_palette(RingStyle::Default, None), palette(default)),
        (ring_palette(RingStyle::Calm, None), palette(calm)),
        (
            ring_palette(RingStyle::Custom, Some(&custom)),
            palette(custom_palette),
        ),
        (ring_palette(RingStyle::Custom, None), palette(default)),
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
fn ring_colors_read_from_the_file_and_round_trip() {
    let text = "ring_colors = { outer_on_pace = \"#112233\", outer_over_pace = \"#445566\", inner_on_pace = \"#778899\", inner_over_pace = \"#AABBCC\" }\n";
    let expected = RingColors {
        outer_on_pace: hex("#112233"),
        outer_over_pace: hex("#445566"),
        inner_on_pace: hex("#778899"),
        inner_over_pace: hex("#AABBCC"),
    };
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(settings.ring_colors, Some(expected));
    let written = settings.to_toml();
    assert_eq!(
        Settings::from_toml(&written).unwrap().ring_colors,
        Some(expected)
    );
}

#[test]
fn ring_colors_read_each_slot_on_its_own_and_a_bad_one_takes_its_default() {
    let cases = [
        (
            "ring_colors = { outer_on_pace = \"#11223\", outer_over_pace = \"#445566\", inner_on_pace = \"#778899\", inner_over_pace = \"#AABBCC\" }\n",
            RingColors {
                outer_on_pace: DEFAULT_RING_COLORS.outer_on_pace,
                outer_over_pace: hex("#445566"),
                inner_on_pace: hex("#778899"),
                inner_over_pace: hex("#AABBCC"),
            },
        ),
        (
            "ring_colors = { outer_on_pace = \"#112233\", outer_over_pace = \"#445566\", inner_on_pace = \"#778899\" }\n",
            RingColors {
                outer_on_pace: hex("#112233"),
                outer_over_pace: hex("#445566"),
                inner_on_pace: hex("#778899"),
                inner_over_pace: DEFAULT_RING_COLORS.inner_over_pace,
            },
        ),
    ];
    for (text, expected) in cases {
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(settings.ring_colors, Some(expected), "{text}");
    }
}
