use super::*;

fn groups() -> BTreeMap<String, Vec<String>> {
    BTreeMap::from([(
        "qwen3-32b".to_string(),
        vec![
            "ollama/qwen3:32b-q4_k_m".to_string(),
            "ollama/qwen3:32b-q8_0".to_string(),
        ],
    )])
}

#[test]
fn model_groups_round_trip_through_the_file() {
    let settings = Settings {
        model_groups: groups(),
        ..Settings::default()
    };
    let written = settings.to_toml();
    assert!(written.contains("[model_groups]"), "{written}");
    assert!(written.contains("ollama/qwen3:32b-q4_k_m"), "{written}");
    assert_eq!(
        Settings::from_toml(&written).unwrap().model_groups,
        groups()
    );
}

#[test]
fn an_old_file_without_the_section_loads_an_empty_map() {
    let settings = Settings::from_toml("session_filters = []\n").unwrap();
    assert!(settings.model_groups.is_empty());
    assert!(!settings.to_toml().contains("model_groups"));
}

#[test]
fn a_broken_member_leaves_the_group_and_the_prices_alone() {
    let text = "[prices.\"m\"]\ninput = 1.0\n\n[model_groups]\nqwen3-32b = [\"\", \"ollama/x\"]\n";
    let settings = Settings::from_toml(text).unwrap();
    assert_eq!(
        settings.model_groups["qwen3-32b"],
        vec!["".to_string(), "ollama/x".to_string()]
    );
    assert!(settings.prices.contains_key("m"));
}

#[test]
fn a_malformed_groups_table_falls_back_to_empty_without_an_error() {
    let settings = Settings::from_toml("model_groups = 5\n[prices.\"m\"]\ninput = 1.0\n").unwrap();
    assert!(settings.model_groups.is_empty());
    assert!(settings.prices.contains_key("m"));
}

#[test]
fn with_model_groups_replaces_the_table_and_keeps_other_keys() {
    let text = with_model_groups(
        "session_filters = []\n[model_groups]\nold = [\"a\"]\n",
        &groups(),
    )
    .expect("a valid file has a rewrite");
    assert!(!text.contains("old"), "{text}");
    let settings = Settings::from_toml(&text).unwrap();
    assert_eq!(settings.model_groups, groups());
    assert_eq!(settings.session_filters, Vec::<String>::new());
    let cleared = with_model_groups(&text, &BTreeMap::new()).expect("a valid file");
    assert!(!cleared.contains("model_groups"), "{cleared}");
}
