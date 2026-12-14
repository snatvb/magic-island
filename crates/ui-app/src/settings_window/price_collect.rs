use std::collections::BTreeMap;

use magic_island_pricing::{
    DEFAULT_TIER_THRESHOLD, ModelPrice, PriceInputError, PriceOverride, PriceTable, Tier,
    parse_price_input, parse_threshold,
};

use super::FIELDS;
use super::price_format::{price_texts, price_values};
use super::price_rows::{PriceRow, Source};

const FIELD_NAMES: [&str; FIELDS] = [
    "Input",
    "Output",
    "Cache read",
    "Cache write 5m",
    "Cache write 1h",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Collected {
    pub changes: BTreeMap<String, Option<PriceOverride>>,
    pub errors: Vec<String>,
}

fn field_message(field: usize, error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative => format!("{}: negative", FIELD_NAMES[field]),
        PriceInputError::NotANumber => format!("{}: not a number", FIELD_NAMES[field]),
        PriceInputError::TooLarge => {
            format!("{}: more than $10000 per 1M tokens", FIELD_NAMES[field])
        }
    }
}

fn threshold_message(error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative | PriceInputError::NotANumber => {
            "Long context threshold: not a whole number".to_string()
        }
        PriceInputError::TooLarge => "Long context threshold: too large".to_string(),
    }
}

fn to_model_price(values: [Option<f64>; FIELDS]) -> ModelPrice {
    ModelPrice {
        input: values[0].unwrap_or(0.0),
        output: values[1].unwrap_or(0.0),
        cache_read: values[2],
        cache_write_5m: values[3],
        cache_write_1h: values[4],
        long_context: None,
    }
}

const CACHE_FIRST: usize = 2;

fn merge_fields(
    fields: &[String; FIELDS],
    base: Option<&ModelPrice>,
    mut bad: impl FnMut(usize, PriceInputError) -> f64,
) -> [Option<f64>; FIELDS] {
    let base_texts = base.map(price_texts);
    let base_values = base.map(price_values);
    let mut values = [None; FIELDS];
    for (field, text) in fields.iter().enumerate() {
        let same_as_base = base_texts
            .as_ref()
            .is_some_and(|texts| texts[field] == *text);
        values[field] = if same_as_base {
            base_values.and_then(|kept| kept[field])
        } else if field >= CACHE_FIRST && text.trim().is_empty() {
            None
        } else {
            Some(parse_price_input(text).unwrap_or_else(|error| bad(field, error)))
        };
    }
    values
}

pub(super) fn merged_price(
    fields: &[String; FIELDS],
    base: Option<&ModelPrice>,
) -> Result<ModelPrice, String> {
    let mut first_error = None;
    let values = merge_fields(fields, base, |field, error| {
        if first_error.is_none() {
            first_error = Some(field_message(field, error));
        }
        0.0
    });
    match first_error {
        Some(message) => Err(message),
        None => Ok(to_model_price(values)),
    }
}

fn merged_or_base(fields: &[String; FIELDS], base: Option<&ModelPrice>) -> ModelPrice {
    let base_values = base.map(price_values);
    let values = merge_fields(fields, base, |field, _| {
        base_values.and_then(|kept| kept[field]).unwrap_or(0.0)
    });
    to_model_price(values)
}

fn merge_threshold(threshold: &str, base: Option<&Tier>) -> Result<u64, PriceInputError> {
    match base {
        Some(tier) if threshold == tier.above_prompt_tokens.to_string() => {
            Ok(tier.above_prompt_tokens)
        }
        _ => parse_threshold(threshold),
    }
}

fn merged_tier(row: &PriceRow, base: Option<&Tier>) -> Result<Option<Box<Tier>>, String> {
    if !row.long_context {
        return Ok(None);
    }
    let above = merge_threshold(&row.tier_threshold, base).map_err(threshold_message)?;
    let price = merged_price(&row.tier_fields, base.map(|tier| &tier.price))?;
    Ok(Some(Box::new(Tier {
        above_prompt_tokens: above,
        price,
    })))
}

fn row_price(row: &PriceRow, base: Option<&ModelPrice>) -> Result<ModelPrice, String> {
    let mut price = merged_price(&row.fields, base)?;
    price.long_context = merged_tier(row, base.and_then(|price| price.long_context.as_deref()))?;
    Ok(price)
}

pub fn collect_changes(
    rows: &[PriceRow],
    base: &BTreeMap<String, PriceOverride>,
    resolving: &PriceTable,
) -> Collected {
    let mut changes = BTreeMap::new();
    let mut errors = Vec::new();
    for row in rows {
        let error = match (&row.source, base.get(&row.model)) {
            (Source::BuiltIn, Some(_)) => {
                changes.insert(row.model.clone(), None);
                String::new()
            }
            (Source::BuiltIn, None) => String::new(),
            (_, base_override) => collect_custom(row, base_override, resolving, &mut changes),
        };
        errors.push(error);
    }
    Collected { changes, errors }
}

fn collect_custom(
    row: &PriceRow,
    base_override: Option<&PriceOverride>,
    resolving: &PriceTable,
    changes: &mut BTreeMap<String, Option<PriceOverride>>,
) -> String {
    match &row.source {
        Source::Linked { target } => {
            let intended = PriceOverride::Linked {
                model: target.clone(),
            };
            if base_override != Some(&intended) {
                changes.insert(row.model.clone(), Some(intended));
            }
            String::new()
        }
        Source::Custom { origin } => {
            let merge_base = match base_override {
                Some(PriceOverride::Custom { price, .. }) => Some(price.clone()),
                _ => origin
                    .as_deref()
                    .and_then(|target| resolving.base_price(target)),
            };
            match row_price(row, merge_base.as_ref()) {
                Ok(parsed) => {
                    let all_zero = price_values(&parsed)
                        .iter()
                        .all(|value| value.is_none_or(|value| value == 0.0));
                    let intended = PriceOverride::Custom {
                        price: parsed,
                        based_on: origin.clone(),
                    };
                    if row.added && all_zero && !row.long_context {
                        if base_override.is_some() {
                            changes.insert(row.model.clone(), None);
                        }
                    } else if base_override != Some(&intended) {
                        changes.insert(row.model.clone(), Some(intended));
                    }
                    String::new()
                }
                Err(message) => {
                    if let Some(target) = broken_link_target(row, base_override) {
                        let price = match merge_base.as_ref() {
                            Some(base) => broken_copy_price(row, base),
                            None => merged_or_base(&row.fields, None),
                        };
                        changes.insert(
                            row.model.clone(),
                            Some(PriceOverride::Custom {
                                price,
                                based_on: Some(target.to_string()),
                            }),
                        );
                    }
                    format!("{message}; the last valid price stays in use")
                }
            }
        }
        Source::Grouped => {
            let merge_base = match base_override {
                Some(PriceOverride::Custom { price, .. }) => Some(price.clone()),
                Some(PriceOverride::Linked { model }) => resolving.base_price(model),
                None => None,
            };
            match row_price(row, merge_base.as_ref()) {
                Ok(parsed) => {
                    let all_zero = price_values(&parsed)
                        .iter()
                        .all(|value| value.is_none_or(|value| value == 0.0));
                    if merge_base.is_none() && all_zero && !row.long_context {
                        return String::new();
                    }
                    let untouched = merge_base.as_ref() == Some(&parsed);
                    let intended = match (base_override, untouched) {
                        (Some(PriceOverride::Linked { model }), true) => PriceOverride::Linked {
                            model: model.clone(),
                        },
                        _ => PriceOverride::Custom {
                            price: parsed,
                            based_on: None,
                        },
                    };
                    if base_override != Some(&intended) {
                        changes.insert(row.model.clone(), Some(intended));
                    }
                    String::new()
                }
                Err(message) => format!("{message}; the last valid price stays in use"),
            }
        }
        Source::BuiltIn => String::new(),
    }
}

fn broken_link_target<'a>(
    row: &PriceRow,
    base_override: Option<&'a PriceOverride>,
) -> Option<&'a str> {
    let origin = row.source.origin();
    match base_override {
        Some(PriceOverride::Linked { model }) if origin == Some(model.as_str()) => Some(model),
        _ => None,
    }
}

fn broken_copy_price(row: &PriceRow, base: &ModelPrice) -> ModelPrice {
    let mut price = merged_or_base(&row.fields, Some(base));
    if row.long_context {
        let base_tier = base.long_context.as_deref();
        let above = merge_threshold(&row.tier_threshold, base_tier).unwrap_or_else(|_| {
            base_tier
                .map(|tier| tier.above_prompt_tokens)
                .unwrap_or(DEFAULT_TIER_THRESHOLD)
        });
        price.long_context = Some(Box::new(Tier {
            above_prompt_tokens: above,
            price: merged_or_base(&row.tier_fields, base_tier.map(|tier| &tier.price)),
        }));
    }
    price
}
