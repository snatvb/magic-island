use std::collections::BTreeMap;
use std::fs;

use super::test_support::{TempDir, moved_position, read_back, tmp_files};
use super::*;
use magic_island_settings::Position;

fn qwen_price() -> magic_island_pricing::ModelPrice {
    magic_island_pricing::ModelPrice {
        input: 0.5,
        output: 2.0,
        cache_read: Some(0.05),
        cache_write_5m: Some(0.0),
        cache_write_1h: Some(0.0),
        long_context: None,
    }
}

fn qwen_changes() -> BTreeMap<String, Option<magic_island_pricing::PriceOverride>> {
    BTreeMap::from([("qwen3.8-flash-next".to_string(), Some(qwen_price().into()))])
}

fn qwen_prices() -> BTreeMap<String, magic_island_pricing::PriceOverride> {
    BTreeMap::from([("qwen3.8-flash-next".to_string(), qwen_price().into())])
}

#[test]
fn save_prices_creates_a_file_with_defaults_when_it_is_missing() {
    let dir = TempDir::new("save-prices-new");
    let file = dir.path.join("settings.toml");
    let written = save_prices(&file, &qwen_changes()).unwrap();
    assert_eq!(written, qwen_prices());
    assert_eq!(read_back(&file).prices, qwen_prices());
    assert_eq!(read_back(&file).position, Position::default());
}

#[test]
fn save_prices_on_a_missing_file_ignores_models_it_only_removes() {
    let dir = TempDir::new("save-prices-new-partial");
    let file = dir.path.join("settings.toml");
    let changes = BTreeMap::from([
        ("gone".to_string(), None),
        ("qwen3.8-flash-next".to_string(), Some(qwen_price().into())),
    ]);
    let written = save_prices(&file, &changes).unwrap();
    assert_eq!(written, qwen_prices());
    assert_eq!(read_back(&file).prices, qwen_prices());
}

#[test]
fn save_prices_keeps_the_saved_position() {
    let dir = TempDir::new("save-prices-position");
    let file = dir.write(
        "settings.toml",
        "[position]\nmonitor = \"\\\\\\\\.\\\\DISPLAY2\"\n[position.placement]\nmode = \"free\"\nx = 40\ny = 20\n",
    );
    save_prices(&file, &qwen_changes()).unwrap();
    let settings = read_back(&file);
    assert_eq!(settings.position, moved_position());
    assert_eq!(settings.prices, qwen_prices());
}

#[test]
fn save_prices_keeps_a_price_it_was_not_asked_about() {
    let dir = TempDir::new("save-prices-hand-added");
    let file = dir.write(
        "settings.toml",
        "[prices.\"gemini-cheap\"]\ninput = 0.075\noutput = 0.3\ncache_read = 0.01875\n",
    );
    save_prices(&file, &qwen_changes()).unwrap();
    let settings = read_back(&file);
    assert_eq!(settings.prices["qwen3.8-flash-next"], qwen_price().into());
    assert_eq!(
        settings.prices["gemini-cheap"],
        magic_island_pricing::ModelPrice {
            input: 0.075,
            output: 0.3,
            cache_read: Some(0.01875),
            ..Default::default()
        }
        .into()
    );
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("input = 0.075"), "{text}");
    assert!(text.contains("cache_read = 0.01875"), "{text}");
}

#[test]
fn save_prices_keeps_an_unknown_field_inside_a_price_table() {
    let dir = TempDir::new("save-prices-unknown-field");
    let file = dir.write(
        "settings.toml",
        "[prices.\"qwen3.8-flash-next\"]\ninput = 9.0\nbatch_discount = 0.5\n",
    );
    save_prices(&file, &qwen_changes()).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("batch_discount = 0.5"), "{text}");
    assert_eq!(
        read_back(&file).prices["qwen3.8-flash-next"],
        qwen_price().into()
    );
}

#[test]
fn save_prices_removes_only_the_named_model() {
    let dir = TempDir::new("save-prices-remove");
    let file = dir.write(
        "settings.toml",
        "[prices.\"gone\"]\ninput = 1.0\n[prices.\"kept\"]\ninput = 2.0\n",
    );
    let changes = BTreeMap::from([("gone".to_string(), None)]);
    let written = save_prices(&file, &changes).unwrap();
    assert_eq!(written.keys().collect::<Vec<_>>(), vec!["kept"]);
    assert_eq!(
        read_back(&file).prices.keys().collect::<Vec<_>>(),
        vec!["kept"]
    );
}

#[test]
fn save_prices_keeps_keys_this_version_does_not_know() {
    let dir = TempDir::new("save-prices-unknown-keys");
    let file = dir.write(
        "settings.toml",
        "start_hidden = true\nsession_filters = [\"-x-\"]\n",
    );
    save_prices(&file, &qwen_changes()).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains("start_hidden = true"), "{text}");
    let settings = read_back(&file);
    assert_eq!(settings.session_filters, vec!["-x-".to_string()]);
    assert_eq!(settings.prices, qwen_prices());
}

#[test]
fn save_prices_refuses_a_half_typed_file_without_touching_it() {
    let dir = TempDir::new("save-prices-half-typed");
    let half_typed = "session_filters = []\n[prices.other\n".to_string();
    let file = dir.write("settings.toml", &half_typed);
    let error = save_prices(&file, &qwen_changes()).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    assert!(
        error.to_string().contains("the prices were not saved"),
        "{error}"
    );
    assert_eq!(fs::read(&file).unwrap(), half_typed.as_bytes());
    assert!(
        tmp_files(&dir.path).is_empty(),
        "{:?}",
        tmp_files(&dir.path)
    );
}

#[test]
fn save_model_groups_writes_the_key_and_keeps_other_keys() {
    let dir = TempDir::new("save-groups");
    let file = dir.write("settings.toml", "show_speed = true\n");
    let groups = BTreeMap::from([("g".to_string(), vec!["a".to_string()])]);
    let written = save_model_groups(&file, &groups).unwrap();
    assert_eq!(written, groups);
    let settings = read_back(&file);
    assert_eq!(settings.model_groups, groups);
    assert!(settings.show_speed);
}

#[test]
fn save_model_groups_on_a_missing_file_writes_defaults_plus_the_key() {
    let dir = TempDir::new("save-groups-new");
    let file = dir.path.join("settings.toml");
    let groups = BTreeMap::from([("g".to_string(), vec!["a".to_string()])]);
    save_model_groups(&file, &groups).unwrap();
    let settings = read_back(&file);
    assert_eq!(settings.model_groups, groups);
    assert_eq!(settings.position, Position::default());
}

#[test]
fn save_compare_against_writes_the_key_and_keeps_other_keys() {
    let dir = TempDir::new("save-compare");
    let file = dir.write("settings.toml", "show_speed = true\n");
    save_compare_against(&file, &["a".to_string(), "b".to_string()]).unwrap();
    let settings = read_back(&file);
    assert_eq!(
        settings.compare_against,
        Some(vec!["a".to_string(), "b".to_string()])
    );
    assert!(settings.show_speed);
}

#[test]
fn save_compare_against_on_a_missing_file_writes_defaults_plus_the_key() {
    let dir = TempDir::new("save-compare-new");
    let file = dir.path.join("settings.toml");
    save_compare_against(&file, &["a".to_string()]).unwrap();
    let settings = read_back(&file);
    assert_eq!(settings.compare_against, Some(vec!["a".to_string()]));
    assert_eq!(settings.position, Position::default());
}
