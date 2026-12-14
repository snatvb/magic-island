use super::FIELDS;
use magic_island_pricing::{
    DEFAULT_TIER_THRESHOLD, ModelPrice, PriceLookup, PriceSource, PriceTable, Tier, format_price,
};

pub(super) const PRICED_BY_AGENT: &str = "Priced by the agent that ran it";

pub(super) fn price_values(price: &ModelPrice) -> [Option<f64>; FIELDS] {
    [
        Some(price.input),
        Some(price.output),
        price.cache_read,
        price.cache_write_5m,
        price.cache_write_1h,
    ]
}

pub(super) fn price_texts(price: &ModelPrice) -> [String; FIELDS] {
    price_values(price).map(|value| value.map_or(String::new(), format_price))
}

pub(super) fn builtin_fields(lookup: &PriceLookup) -> [String; FIELDS] {
    match lookup {
        PriceLookup::Priced { price, .. } => price_texts(price),
        _ => [""; FIELDS].map(str::to_string),
    }
}

pub(super) fn tier_texts(tier: &Tier) -> (String, [String; FIELDS]) {
    (
        tier.above_prompt_tokens.to_string(),
        price_texts(&tier.price),
    )
}

pub(super) fn untiered_texts() -> (String, [String; FIELDS]) {
    (
        DEFAULT_TIER_THRESHOLD.to_string(),
        [""; FIELDS].map(str::to_string),
    )
}

fn rates_text(price: &ModelPrice) -> String {
    format!(
        "${} input · ${} output",
        format_price(price.input),
        format_price(price.output)
    )
}

fn tier_note(tier: Option<&Tier>) -> String {
    tier.map_or_else(String::new, |tier| {
        format!(
            " · long context above {}",
            crate::usage_window::token_count(tier.above_prompt_tokens)
        )
    })
}

pub(super) fn own_price_text(price: &ModelPrice) -> String {
    format!(
        "My price: {}{}",
        rates_text(price),
        tier_note(price.long_context.as_deref())
    )
}

pub(super) fn linked_text(
    target: &str,
    lookup: &PriceLookup,
    price: Option<&ModelPrice>,
) -> String {
    format!("Same as {target}: {}", target_line(lookup, price))
}

pub(super) fn target_line(lookup: &PriceLookup, price: Option<&ModelPrice>) -> String {
    match lookup {
        PriceLookup::Free => "Free".to_string(),
        PriceLookup::Unknown => "no price found, counted as $0".to_string(),
        PriceLookup::Priced { .. } => match price {
            Some(price) => format!(
                "{}{}",
                rates_text(price),
                tier_note(price.long_context.as_deref())
            ),
            None => "Free".to_string(),
        },
    }
}

pub(super) fn origin_text(target: &str) -> String {
    format!("Copied from {target}")
}

pub(super) fn builtin_text(table: &PriceTable, model: &str, lookup: &PriceLookup) -> String {
    match lookup {
        PriceLookup::Free => "Free".to_string(),
        PriceLookup::Unknown => "Not in the built-in table, counted as $0".to_string(),
        PriceLookup::Priced { price, source } => {
            let rates = rates_text(price) + &tier_note(table.builtin_tier(model).as_ref());
            match source {
                PriceSource::Family => {
                    let family = table.family_of(model).unwrap_or_default();
                    format!("Built-in, priced as {family}: {rates}")
                }
                _ => format!("Built-in: {rates}"),
            }
        }
    }
}
