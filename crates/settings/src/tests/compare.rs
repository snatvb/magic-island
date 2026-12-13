use super::*;

#[test]
fn compare_against_loads_and_round_trips() {
    let rows: &[(&str, Option<Vec<String>>, bool)] = &[
        ("", None, false),
        ("compare_against = []\n", Some(Vec::new()), false),
        ("compare_against = 5\nshow_speed = true\n", None, true),
        (
            "compare_against = [\"a\", \"b\"]\n",
            Some(vec!["a".to_string(), "b".to_string()]),
            false,
        ),
    ];
    for (text, expected, show_speed) in rows {
        let settings = Settings::from_toml(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
        assert_eq!(&settings.compare_against, expected, "{text:?}");
        assert_eq!(settings.show_speed, *show_speed, "{text:?}");
        let again = Settings::from_toml(&settings.to_toml()).unwrap();
        assert_eq!(
            again.compare_against, settings.compare_against,
            "{text:?} round trip"
        );
    }
}

#[test]
fn with_compare_against_writes_only_that_key_and_keeps_the_rest() {
    let text = with_compare_against("show_speed = true\n", &["a".to_string()])
        .expect("a valid file has a rewrite");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(settings.compare_against, Some(vec!["a".to_string()]));
    assert!(settings.show_speed);
    assert!(text.contains("show_speed"), "{text}");
}
