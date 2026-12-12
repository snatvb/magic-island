use std::collections::BTreeMap;

use magic_island_core::pricing::{
    DEFAULT_TIER_THRESHOLD, ModelPrice, PriceInputError, PriceOverride, PriceTable, Tier,
    parse_price_input, parse_threshold,
};

use super::FIELDS;
use super::price_format::{price_texts, price_values};
use super::price_rows::PriceRow;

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

pub(super) fn merged_price(
    fields: &[String; FIELDS],
    base: Option<&ModelPrice>,
) -> Result<ModelPrice, String> {
    let base_texts = base.map(price_texts);
    let base_values = base.map(price_values);
    let mut values = [0.0; FIELDS];
    for (field, text) in fields.iter().enumerate() {
        values[field] = match (&base_texts, &base_values) {
            (Some(texts), Some(kept)) if *text == texts[field] => kept[field],
            _ => parse_price_input(text).map_err(|error| field_message(field, error))?,
        };
    }
    Ok(ModelPrice {
        input: values[0],
        output: values[1],
        cache_read: values[2],
        cache_write_5m: values[3],
        cache_write_1h: values[4],
        long_context: None,
    })
}

fn threshold_message(error: PriceInputError) -> String {
    match error {
        PriceInputError::Negative | PriceInputError::NotANumber => {
            "Long context threshold: not a whole number".to_string()
        }
        PriceInputError::TooLarge => "Long context threshold: too large".to_string(),
    }
}

fn merged_tier(row: &PriceRow, base: Option<&Tier>) -> Result<Option<Box<Tier>>, String> {
    if !row.long_context {
        return Ok(None);
    }
    let above_prompt_tokens = match base {
        Some(tier) if row.tier_threshold == tier.above_prompt_tokens.to_string() => {
            tier.above_prompt_tokens
        }
        _ => parse_threshold(&row.tier_threshold).map_err(threshold_message)?,
    };
    let price = merged_price(&row.tier_fields, base.map(|tier| &tier.price))?;
    Ok(Some(Box::new(Tier {
        above_prompt_tokens,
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
        let error = match (row.custom, base.get(&row.model)) {
            (false, Some(_)) => {
                changes.insert(row.model.clone(), None);
                String::new()
            }
            (false, None) => String::new(),
            (true, base_override) => collect_custom(row, base_override, resolving, &mut changes),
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
    if row.linked {
        if let Some(target) = row.based_on.as_deref() {
            let intended = PriceOverride::Linked {
                model: target.to_string(),
            };
            if base_override != Some(&intended) {
                changes.insert(row.model.clone(), Some(intended));
            }
        }
        return String::new();
    }
    let merge_base = match base_override {
        Some(PriceOverride::Custom { price, .. }) => Some(price.clone()),
        _ => row
            .based_on
            .as_deref()
            .and_then(|target| resolving.base_price(target)),
    };
    match row_price(row, merge_base.as_ref()) {
        Ok(parsed) => {
            let all_zero = price_values(&parsed).iter().all(|value| *value == 0.0);
            let intended = PriceOverride::Custom {
                price: parsed,
                based_on: row.based_on.clone(),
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

fn broken_link_target<'a>(
    row: &PriceRow,
    base_override: Option<&'a PriceOverride>,
) -> Option<&'a str> {
    match base_override {
        Some(PriceOverride::Linked { model })
            if row.based_on.as_deref() == Some(model.as_str()) =>
        {
            Some(model)
        }
        _ => None,
    }
}

fn merged_or_base(fields: &[String; FIELDS], base: Option<&ModelPrice>) -> ModelPrice {
    let base_texts = base.map(price_texts);
    let base_values = base.map(price_values);
    let mut values = [0.0; FIELDS];
    for (field, text) in fields.iter().enumerate() {
        values[field] = match (&base_texts, &base_values) {
            (Some(texts), Some(kept)) if *text == texts[field] => kept[field],
            _ => parse_price_input(text)
                .unwrap_or_else(|_| base_values.as_ref().map_or(0.0, |kept| kept[field])),
        };
    }
    ModelPrice {
        input: values[0],
        output: values[1],
        cache_read: values[2],
        cache_write_5m: values[3],
        cache_write_1h: values[4],
        long_context: None,
    }
}

fn broken_copy_price(row: &PriceRow, base: &ModelPrice) -> ModelPrice {
    let mut price = merged_or_base(&row.fields, Some(base));
    if row.long_context {
        let base_tier = base.long_context.as_deref();
        let above = match base_tier {
            Some(tier) if row.tier_threshold == tier.above_prompt_tokens.to_string() => {
                tier.above_prompt_tokens
            }
            Some(tier) => parse_threshold(&row.tier_threshold).unwrap_or(tier.above_prompt_tokens),
            None => parse_threshold(&row.tier_threshold).unwrap_or(DEFAULT_TIER_THRESHOLD),
        };
        price.long_context = Some(Box::new(Tier {
            above_prompt_tokens: above,
            price: merged_or_base(&row.tier_fields, base_tier.map(|tier| &tier.price)),
        }));
    }
    price
}
