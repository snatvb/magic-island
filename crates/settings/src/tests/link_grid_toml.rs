use super::*;
use magic_island_pricing::PriceOverride;

fn check<T>(row: &str, expected: T, actual: T)
where
    T: PartialEq + std::fmt::Debug,
{
    assert_eq!(
        expected, actual,
        "grid row {row}: expected {expected:?}, got {actual:?}"
    );
}

fn custom(
    input: f64,
    output: f64,
    cache_read: Option<f64>,
    w5m: Option<f64>,
    w1h: Option<f64>,
) -> PriceOverride {
    ModelPrice {
        input,
        output,
        cache_read,
        cache_write_5m: w5m,
        cache_write_1h: w1h,
        ..ModelPrice::default()
    }
    .into()
}

struct TomlState {
    name: &'static str,
    entry: &'static str,
    loaded: Option<PriceOverride>,
    written_has: &'static [&'static str],
    written_lacks: &'static [&'static str],
}

fn tom_states() -> Vec<TomlState> {
    vec![
        TomlState {
            name: "custom",
            entry: "[prices.\"m\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\ncache_write_5m = 0.5\ncache_write_1h = 1.0\n",
            loaded: Some(custom(1.0, 2.0, Some(0.1), Some(0.5), Some(1.0))),
            written_has: &["input = 1", "output = 2", "cache_read = 0.1"],
            written_lacks: &["based_on", "same_as", "long_context"],
        },
        TomlState {
            name: "custom-with-based-on",
            entry: "[prices.\"m\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\nbased_on = \"x\"\n",
            loaded: Some(PriceOverride::Custom {
                price: ModelPrice {
                    input: 1.0,
                    output: 2.0,
                    ..ModelPrice::default()
                },
                based_on: Some("x".to_string()),
            }),
            written_has: &["based_on = \"x\"", "input = 1"],
            written_lacks: &["same_as"],
        },
        TomlState {
            name: "linked",
            entry: "[prices.\"m\"]\nsame_as = \"x\"\n",
            loaded: Some(PriceOverride::Linked {
                model: "x".to_string(),
            }),
            written_has: &["same_as = \"x\""],
            written_lacks: &["input", "output", "cache_read", "based_on", "long_context"],
        },
        TomlState {
            name: "linked-with-numbers",
            entry: "[prices.\"m\"]\nsame_as = \"x\"\ninput = 1.0\noutput = 2.0\n",
            loaded: Some(PriceOverride::Linked {
                model: "x".to_string(),
            }),
            written_has: &["same_as = \"x\""],
            written_lacks: &["input", "output"],
        },
        TomlState {
            name: "based-on-without-numbers",
            entry: "[prices.\"m\"]\nbased_on = \"x\"\n",
            loaded: Some(PriceOverride::Custom {
                price: ModelPrice::default(),
                based_on: Some("x".to_string()),
            }),
            written_has: &["based_on = \"x\"", "input = 0"],
            written_lacks: &["same_as"],
        },
        TomlState {
            name: "empty-same-as",
            entry: "[prices.\"m\"]\nsame_as = \"\"\n",
            loaded: None,
            written_has: &[],
            written_lacks: &[],
        },
        TomlState {
            name: "empty-based-on",
            entry: "[prices.\"m\"]\ninput = 1.0\nbased_on = \"\"\n",
            loaded: None,
            written_has: &[],
            written_lacks: &[],
        },
        TomlState {
            name: "unknown-keys",
            entry: "[prices.\"m\"]\ninput = 1.0\noutput = 0.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\nbatch_discount = 0.5\n",
            loaded: Some(custom(1.0, 0.0, None, None, None)),
            written_has: &["batch_discount = 0.5", "input = 1"],
            written_lacks: &["same_as"],
        },
    ]
}

#[test]
fn the_toml_grid_loads_saves_and_switches_entries() {
    for state in tom_states() {
        let text = state.entry;
        match state.loaded {
            Some(expected) => {
                let settings = Settings::from_toml(text)
                    .unwrap_or_else(|error| panic!("{} must load: {error}", state.name));
                check(
                    &format!("{}: load", state.name),
                    Some(expected.clone()),
                    settings.prices.get("m").cloned(),
                );
                let written = with_price_changes(
                    text,
                    &BTreeMap::from([("m".to_string(), Some(expected.clone()))]),
                )
                .unwrap_or_else(|| panic!("{} must write", state.name));
                for key in state.written_has {
                    check(
                        &format!("{}: written has {key}", state.name),
                        true,
                        written.contains(key),
                    );
                }
                for key in state.written_lacks {
                    check(
                        &format!("{}: written lacks {key}", state.name),
                        false,
                        written.contains(key),
                    );
                }
                let reloaded = Settings::from_toml(&written)
                    .unwrap_or_else(|error| panic!("{} must reload: {error}", state.name));
                check(
                    &format!("{}: reload", state.name),
                    Some(expected),
                    reloaded.prices.get("m").cloned(),
                );
                let round_tripped = Settings::from_toml(&settings.to_toml()).unwrap();
                check(
                    &format!("{}: to_toml round trip", state.name),
                    settings.prices,
                    round_tripped.prices,
                );
            }
            None => {
                check(
                    &format!("{}: load refuses", state.name),
                    true,
                    Settings::from_toml(text).is_err(),
                );
            }
        }
    }
}

#[test]
fn the_toml_grid_switches_an_entry_between_states() {
    let linked = "[prices.\"m\"]\nsame_as = \"x\"\n";
    let to_custom = with_price_changes(
        linked,
        &BTreeMap::from([(
            "m".to_string(),
            Some(custom(1.0, 2.0, Some(0.0), Some(0.0), Some(0.0))),
        )]),
    )
    .unwrap();
    check(
        "linked to custom: no same_as",
        false,
        to_custom.contains("same_as"),
    );
    check(
        "linked to custom: numbers",
        true,
        to_custom.contains("input = 1"),
    );
    let back = Settings::from_toml(&to_custom).unwrap();
    check(
        "linked to custom: reload",
        Some(custom(1.0, 2.0, Some(0.0), Some(0.0), Some(0.0))),
        back.prices.get("m").cloned(),
    );

    let tiered_custom = "[prices.\"m\"]\ninput = 1.0\nbased_on = \"x\"\n\n[prices.\"m\".long_context]\nabove_prompt_tokens = 100000\ninput = 3.0\n";
    let to_linked = with_price_changes(
        tiered_custom,
        &BTreeMap::from([(
            "m".to_string(),
            Some(PriceOverride::Linked {
                model: "y".to_string(),
            }),
        )]),
    )
    .unwrap();
    for key in ["input", "based_on", "long_context", "above_prompt_tokens"] {
        check(
            &format!("custom to linked: lacks {key}"),
            false,
            to_linked.contains(key),
        );
    }
    check(
        "custom to linked: same_as",
        true,
        to_linked.contains("same_as = \"y\""),
    );
    let back = Settings::from_toml(&to_linked).unwrap();
    check(
        "custom to linked: reload",
        Some(PriceOverride::Linked {
            model: "y".to_string(),
        }),
        back.prices.get("m").cloned(),
    );
}

#[test]
fn the_toml_grid_loads_an_old_file_without_origin() {
    let settings =
        Settings::from_toml("[prices.\"my-model\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.1\n")
            .unwrap();
    check(
        "old file",
        Some(PriceOverride::Custom {
            price: ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: Some(0.1),
                ..ModelPrice::default()
            },
            based_on: None,
        }),
        settings.prices.get("my-model").cloned(),
    );
}
