use super::*;

#[test]
fn compare_against_round_trips_through_toml() {
    let settings = Settings {
        compare_against: Some(vec!["a".to_string(), "b".to_string()]),
        ..Settings::default()
    };
    let text = settings.to_toml();
    assert_eq!(
        Settings::from_toml(&text).unwrap().compare_against,
        Some(vec!["a".to_string(), "b".to_string()])
    );
}

#[test]
fn compare_against_is_none_when_the_key_is_absent() {
    assert_eq!(Settings::from_toml("").unwrap().compare_against, None);
}

#[test]
fn an_empty_compare_against_is_respected() {
    assert_eq!(
        Settings::from_toml("compare_against = []\n")
            .unwrap()
            .compare_against,
        Some(Vec::new())
    );
}

#[test]
fn a_wrong_type_compare_against_is_treated_as_absent_and_the_file_still_loads() {
    let settings = Settings::from_toml("compare_against = 5\nshow_speed = true\n").unwrap();
    assert_eq!(settings.compare_against, None);
    assert!(settings.show_speed);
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
