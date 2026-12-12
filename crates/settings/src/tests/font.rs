use super::*;

#[test]
fn font_reads_its_family_name_and_absent_or_empty_reads_as_none() {
    let cases: [(&str, Option<&str>); 3] = [
        ("font = \"Inter\"\n", Some("Inter")),
        ("show_speed = true\n", None),
        ("font = \"\"\n", None),
    ];
    for (text, expected) in cases {
        let settings = Settings::from_toml(text).unwrap();
        assert_eq!(settings.font.as_deref(), expected, "{text}");
    }
}

#[test]
fn saving_no_font_removes_the_key_and_saving_a_font_writes_it() {
    let saved = with_font("font = \"Inter\"\nshow_speed = true\n", None).unwrap();
    assert!(!saved.contains("font"), "{saved}");
    assert!(saved.contains("show_speed = true"), "{saved}");
    let saved = with_font("", Some("Inter")).unwrap();
    assert!(saved.contains("font = \"Inter\""), "{saved}");
    assert_eq!(
        Settings::from_toml(&saved).unwrap().font.as_deref(),
        Some("Inter")
    );
}
