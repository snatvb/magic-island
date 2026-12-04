use super::*;

#[test]
fn island_size_fixed_factors_scale_the_island_from_half_to_one_and_a_half() {
    let cases = [
        (IslandSize::MenuBar, None),
        (IslandSize::P50, Some(0.5)),
        (IslandSize::P75, Some(0.75)),
        (IslandSize::P100, Some(1.0)),
        (IslandSize::P125, Some(1.25)),
        (IslandSize::P150, Some(1.5)),
    ];
    for (size, factor) in cases {
        assert_eq!(size.fixed_factor(), factor, "{}", size.word());
    }
}

#[test]
fn island_size_reads_its_percent_word_and_reads_absent_or_unknown_as_none() {
    let cases: [(&str, Option<IslandSize>); 6] = [
        ("", None),
        ("island_size = \"50%\"\n", Some(IslandSize::P50)),
        ("island_size = \"150%\"\n", Some(IslandSize::P150)),
        ("island_size = \"menu-bar\"\n", Some(IslandSize::MenuBar)),
        ("island_size = \"80%\"\n", None),
        ("island_size = 100\n", None),
    ];
    for (text, expected) in cases {
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(settings.island_size, expected, "{text}");
    }
}

#[test]
fn island_size_is_written_as_its_percent_word_and_read_back() {
    for size in IslandSize::ALL {
        let text = with_island_size("", *size).unwrap();
        assert!(
            text.contains(&format!("island_size = \"{}\"", size.word())),
            "{text}"
        );
        assert_eq!(Settings::from_toml(&text).unwrap().island_size, Some(*size));
    }
}
