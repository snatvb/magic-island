use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use magic_island_core::pricing::{
    ModelPrice, PriceInputError, PriceLookup, PriceTable, Tier, parse_price_input, parse_threshold,
};
use slint::{ModelRc, SharedString, VecModel};

use super::FIELDS;
use super::price_format::{
    PRICED_BY_AGENT, builtin_text, own_price_text, price_texts, price_values, tier_texts,
    untiered_texts,
};
use crate::PriceRowView;

const FIELD_NAMES: [&str; FIELDS] = [
    "Input",
    "Output",
    "Cache read",
    "Cache write 5m",
    "Cache write 1h",
];

const SYNTHETIC: &str = "<synthetic>";

#[derive(Clone, Debug, PartialEq)]
pub struct PriceRow {
    pub model: String,
    pub builtin: String,
    pub unpriced: bool,
    pub custom: bool,
    pub added: bool,
    pub removable: bool,
    pub fields: [String; FIELDS],
    pub long_context: bool,
    pub tier_threshold: String,
    pub tier_fields: [String; FIELDS],
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collected {
    pub changes: BTreeMap<String, Option<ModelPrice>>,
    pub errors: Vec<String>,
}

#[cfg(test)]
pub fn price_rows(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, ModelPrice>,
    table: &PriceTable,
    unpriced: &BTreeSet<String>,
    reported: &BTreeSet<String>,
) -> Vec<PriceRow> {
    price_rows_with_snapshot(models_seen, overrides, table, unpriced, reported, true)
}

pub fn price_rows_with_snapshot(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, ModelPrice>,
    table: &PriceTable,
    unpriced: &BTreeSet<String>,
    reported: &BTreeSet<String>,
    snapshot_arrived: bool,
) -> Vec<PriceRow> {
    let models: BTreeSet<&String> = models_seen
        .iter()
        .chain(overrides.keys())
        .filter(|model| *model != SYNTHETIC)
        .collect();
    let mut rows: Vec<PriceRow> = models
        .into_iter()
        .map(|model| {
            let lookup = table.builtin_lookup(model);
            let priced_by_agent =
                matches!(lookup, PriceLookup::Unknown) && reported.contains(model);
            let builtin_fields = match &lookup {
                PriceLookup::Priced { price, .. } => price_texts(price),
                _ => ["0"; FIELDS].map(str::to_string),
            };
            let own = overrides.get(model);
            let builtin_tier = table.builtin_tier(model);
            let long_context = own
                .map(|price| price.long_context.is_some())
                .unwrap_or_else(|| builtin_tier.is_some());
            let (tier_threshold, tier_fields) = own
                .and_then(|price| price.long_context.as_deref())
                .or(builtin_tier.as_ref())
                .map(tier_texts)
                .unwrap_or_else(untiered_texts);
            PriceRow {
                model: model.clone(),
                builtin: match own {
                    Some(price) => own_price_text(price),
                    None if priced_by_agent => PRICED_BY_AGENT.to_string(),
                    None => builtin_text(table, model, &lookup),
                },
                unpriced: own.is_none()
                    && matches!(lookup, PriceLookup::Unknown)
                    && !priced_by_agent
                    && unpriced.contains(model),
                custom: own.is_some(),
                added: false,
                removable: snapshot_arrived && !models_seen.contains(model),
                fields: own.map(price_texts).unwrap_or(builtin_fields),
                long_context,
                tier_threshold,
                tier_fields,
            }
        })
        .collect();
    rows.sort_by_key(|row| !row.unpriced);
    rows
}

pub(super) fn new_model_row(
    text: &str,
    existing: &[PriceRow],
    table: &PriceTable,
) -> Result<PriceRow, String> {
    let model = text.trim();
    if model.is_empty() {
        return Err("Type a model id, e.g. gateway/qwen3.8-flash-next".to_string());
    }
    if existing.iter().any(|row| row.model == model) {
        return Err(format!("{model} is already in the list"));
    }
    let lookup = table.builtin_lookup(model);
    let fields = match &lookup {
        PriceLookup::Priced { price, .. } => price_texts(price),
        _ => ["0"; FIELDS].map(str::to_string),
    };
    let (tier_threshold, tier_fields) = table
        .builtin_tier(model)
        .map(|tier| tier_texts(&tier))
        .unwrap_or_else(untiered_texts);
    Ok(PriceRow {
        model: model.to_string(),
        builtin: builtin_text(table, model, &lookup),
        unpriced: matches!(lookup, PriceLookup::Unknown),
        custom: true,
        added: true,
        removable: true,
        fields,
        long_context: false,
        tier_threshold,
        tier_fields,
    })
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

pub fn collect_changes(rows: &[PriceRow], base: &BTreeMap<String, ModelPrice>) -> Collected {
    let mut changes = BTreeMap::new();
    let mut errors = Vec::new();
    for row in rows {
        let error = match (row.custom, base.get(&row.model)) {
            (false, Some(_)) => {
                changes.insert(row.model.clone(), None);
                String::new()
            }
            (false, None) => String::new(),
            (true, None) => match row_price(row, None) {
                Ok(price) => {
                    if !row.added
                        || price_values(&price).iter().any(|value| *value != 0.0)
                        || row.long_context
                    {
                        changes.insert(row.model.clone(), Some(price));
                    }
                    String::new()
                }
                Err(message) => format!("{message}; the last valid price stays in use"),
            },
            (true, Some(price)) => match row_price(row, Some(price)) {
                Ok(parsed) => {
                    if row.added
                        && price_values(&parsed).iter().all(|value| *value == 0.0)
                        && !row.long_context
                    {
                        changes.insert(row.model.clone(), None);
                    } else if parsed != *price {
                        changes.insert(row.model.clone(), Some(parsed));
                    }
                    String::new()
                }
                Err(message) => format!("{message}; the last valid price stays in use"),
            },
        };
        errors.push(error);
    }
    Collected { changes, errors }
}

fn texts(values: &[String]) -> ModelRc<SharedString> {
    ModelRc::from(Rc::new(VecModel::from(
        values
            .iter()
            .map(|text| SharedString::from(text.as_str()))
            .collect::<Vec<SharedString>>(),
    )))
}

pub(super) fn row_view(row: &PriceRow, error: &str) -> PriceRowView {
    PriceRowView {
        model: row.model.as_str().into(),
        builtin: row.builtin.as_str().into(),
        unpriced: row.unpriced,
        custom: row.custom,
        fields: texts(&row.fields),
        error: error.into(),
        removable: row.removable,
        tier_visible: row.custom,
        long_context: row.long_context,
        tier_threshold: row.tier_threshold.as_str().into(),
        tier_fields: texts(&row.tier_fields),
    }
}
