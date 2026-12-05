use crate::model_name::short_model;
use crate::pricing::PriceTable;

#[test]
fn short_model_names_the_known_families() {
    let prices = PriceTable::embedded();
    assert_eq!(short_model(&prices, "claude-opus-5-5"), "opus");
    assert_eq!(short_model(&prices, "claude-fable-5-2"), "fable");
    assert_eq!(
        short_model(&prices, "qwen3.8-flash-next"),
        "qwen3.8-flash-next"
    );
}

#[test]
fn short_model_checks_fable_first_and_ignores_case() {
    let prices = PriceTable::embedded();
    assert_eq!(short_model(&prices, "claude-sonnet-5-5"), "sonnet");
    assert_eq!(short_model(&prices, "claude-haiku-5-5"), "haiku");
    assert_eq!(short_model(&prices, "CLAUDE-OPUS-9"), "opus");
    assert_eq!(short_model(&prices, "fable-opus-mix"), "fable");
}

#[test]
fn short_model_strips_the_provider_prefix_when_no_family_matches() {
    let prices = PriceTable::embedded();
    assert_eq!(
        short_model(&prices, "gateway/qwen3.8-flash-next"),
        "qwen3.8-flash-next"
    );
    assert_eq!(short_model(&prices, "plain-model"), "plain-model");
    assert_eq!(short_model(&prices, "a/b/c"), "c");
}

#[test]
fn short_model_prefers_the_family_over_a_provider_prefix() {
    let prices = PriceTable::embedded();
    assert_eq!(
        short_model(&prices, "anthropic/claude-sonnet-5-5"),
        "sonnet"
    );
}
