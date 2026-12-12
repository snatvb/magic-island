use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use magic_island_core::pricing::{ModelPrice, PriceLookup, PriceOverride, PriceTable, TokenUsage};
use slint::{ModelRc, SharedString, VecModel};

use super::FIELDS;
use super::price_format::{
    PRICED_BY_AGENT, builtin_text, linked_text, own_price_text, price_texts, tier_texts,
    untiered_texts,
};
use crate::PriceRowView;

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
    pub based_on: Option<String>,
    pub linked: bool,
    pub based_options: Vec<String>,
}

struct RowContext<'a> {
    table: &'a PriceTable,
    resolving: &'a PriceTable,
    overrides: &'a BTreeMap<String, PriceOverride>,
    unpriced: &'a BTreeSet<String>,
    reported: &'a BTreeSet<String>,
    models_seen: &'a BTreeSet<String>,
    snapshot_arrived: bool,
}

#[cfg(test)]
pub fn price_rows(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, PriceOverride>,
    table: &PriceTable,
    unpriced: &BTreeSet<String>,
    reported: &BTreeSet<String>,
) -> Vec<PriceRow> {
    price_rows_with_snapshot(models_seen, overrides, table, unpriced, reported, true)
}

pub fn price_rows_with_snapshot(
    models_seen: &BTreeSet<String>,
    overrides: &BTreeMap<String, PriceOverride>,
    table: &PriceTable,
    unpriced: &BTreeSet<String>,
    reported: &BTreeSet<String>,
    snapshot_arrived: bool,
) -> Vec<PriceRow> {
    let mut resolving = table.clone();
    resolving.set_overrides(overrides.clone());
    let context = RowContext {
        table,
        resolving: &resolving,
        overrides,
        unpriced,
        reported,
        models_seen,
        snapshot_arrived,
    };
    let models: BTreeSet<&String> = models_seen
        .iter()
        .chain(overrides.keys())
        .filter(|model| *model != SYNTHETIC)
        .collect();
    let mut rows: Vec<PriceRow> = models
        .into_iter()
        .map(|model| build_row(model, &context))
        .collect();
    rows.sort_by_key(|row| !row.unpriced);
    refresh_based_options(&mut rows, table, &resolving);
    rows
}

fn build_row(model: &str, context: &RowContext<'_>) -> PriceRow {
    let removable = context.snapshot_arrived && !context.models_seen.contains(model);
    match context.overrides.get(model) {
        Some(PriceOverride::Linked { model: target }) => {
            let target_lookup = context.resolving.lookup(target, &TokenUsage::default());
            let base = context.resolving.base_price(target);
            let (long_context, tier_threshold, tier_fields) = linked_tier(base.as_ref());
            PriceRow {
                model: model.to_string(),
                builtin: linked_text(target, &target_lookup, base.as_ref()),
                unpriced: false,
                custom: true,
                added: false,
                removable,
                fields: base
                    .as_ref()
                    .map(price_texts)
                    .unwrap_or_else(|| ["0"; FIELDS].map(str::to_string)),
                long_context,
                tier_threshold,
                tier_fields,
                based_on: Some(target.clone()),
                linked: true,
                based_options: Vec::new(),
            }
        }
        Some(PriceOverride::Custom { price, based_on }) => {
            let builtin_tier = context.table.builtin_tier(model);
            let (long_context, tier_threshold, tier_fields) =
                match price.long_context.as_deref().or(builtin_tier.as_ref()) {
                    Some(tier) => {
                        let (threshold, fields) = tier_texts(tier);
                        (price.long_context.is_some(), threshold, fields)
                    }
                    None => {
                        let (threshold, fields) = untiered_texts();
                        (builtin_tier.is_some(), threshold, fields)
                    }
                };
            PriceRow {
                model: model.to_string(),
                builtin: own_price_text(price),
                unpriced: false,
                custom: true,
                added: false,
                removable,
                fields: price_texts(price),
                long_context,
                tier_threshold,
                tier_fields,
                based_on: based_on.clone(),
                linked: false,
                based_options: Vec::new(),
            }
        }
        None => plain_row(model, context, removable),
    }
}

fn plain_row(model: &str, context: &RowContext<'_>, removable: bool) -> PriceRow {
    let lookup = context.table.builtin_lookup(model);
    let priced_by_agent =
        matches!(lookup, PriceLookup::Unknown) && context.reported.contains(model);
    let builtin_fields = match &lookup {
        PriceLookup::Priced { price, .. } => price_texts(price),
        _ => ["0"; FIELDS].map(str::to_string),
    };
    let builtin_tier = context.table.builtin_tier(model);
    let (tier_threshold, tier_fields) = builtin_tier
        .as_ref()
        .map(tier_texts)
        .unwrap_or_else(untiered_texts);
    PriceRow {
        model: model.to_string(),
        builtin: if priced_by_agent {
            PRICED_BY_AGENT.to_string()
        } else {
            builtin_text(context.table, model, &lookup)
        },
        unpriced: matches!(lookup, PriceLookup::Unknown)
            && !priced_by_agent
            && context.unpriced.contains(model),
        custom: false,
        added: false,
        removable,
        fields: builtin_fields,
        long_context: builtin_tier.is_some(),
        tier_threshold,
        tier_fields,
        based_on: None,
        linked: false,
        based_options: Vec::new(),
    }
}

fn linked_tier(base: Option<&ModelPrice>) -> (bool, String, [String; FIELDS]) {
    match base.and_then(|price| price.long_context.as_deref()) {
        Some(tier) => {
            let (threshold, fields) = tier_texts(tier);
            (true, threshold, fields)
        }
        None => {
            let (threshold, fields) = untiered_texts();
            (false, threshold, fields)
        }
    }
}

pub(super) fn apply_link(row: &mut PriceRow, target: &str, resolving: &PriceTable) {
    let target_lookup = resolving.lookup(target, &TokenUsage::default());
    let base = resolving.base_price(target);
    row.builtin = linked_text(target, &target_lookup, base.as_ref());
    row.fields = base
        .as_ref()
        .map(price_texts)
        .unwrap_or_else(|| ["0"; FIELDS].map(str::to_string));
    let (long_context, tier_threshold, tier_fields) = linked_tier(base.as_ref());
    row.long_context = long_context;
    row.tier_threshold = tier_threshold;
    row.tier_fields = tier_fields;
    row.based_on = Some(target.to_string());
    row.linked = true;
    row.unpriced = false;
}

pub(super) fn apply_builtin(row: &mut PriceRow, table: &PriceTable) {
    let lookup = table.builtin_lookup(&row.model);
    row.fields = match &lookup {
        PriceLookup::Priced { price, .. } => price_texts(price),
        _ => ["0"; FIELDS].map(str::to_string),
    };
    let builtin_tier = table.builtin_tier(&row.model);
    let (tier_threshold, tier_fields) = builtin_tier
        .as_ref()
        .map(tier_texts)
        .unwrap_or_else(untiered_texts);
    row.long_context = builtin_tier.is_some();
    row.tier_threshold = tier_threshold;
    row.tier_fields = tier_fields;
    row.based_on = None;
    row.linked = false;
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
        based_on: None,
        linked: false,
        based_options: vec!["None".to_string()],
    })
}

pub fn refresh_based_options(rows: &mut [PriceRow], table: &PriceTable, resolving: &PriceTable) {
    let offered = offered_models(rows, table, resolving);
    for row in rows.iter_mut() {
        row.based_options = options_for(&row.model, row.based_on.as_deref(), &offered);
    }
}

fn offered_models(
    rows: &[PriceRow],
    table: &PriceTable,
    resolving: &PriceTable,
) -> BTreeSet<String> {
    let mut offered: BTreeSet<String> = table.builtin_models().into_iter().collect();
    for row in rows {
        if row.model == SYNTHETIC {
            continue;
        }
        if matches!(
            resolving.lookup(&row.model, &TokenUsage::default()),
            PriceLookup::Priced { .. }
        ) {
            offered.insert(row.model.clone());
        }
    }
    offered
}

fn options_for(own: &str, based_on: Option<&str>, offered: &BTreeSet<String>) -> Vec<String> {
    let mut options = vec!["None".to_string()];
    options.extend(
        offered
            .iter()
            .filter(|model| model.as_str() != own)
            .cloned(),
    );
    if let Some(target) = based_on {
        let target = target.to_string();
        if !options.contains(&target) {
            options.push(target);
        }
    }
    options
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
    let selected = row
        .based_on
        .as_deref()
        .and_then(|target| row.based_options.iter().position(|option| option == target))
        .unwrap_or(0);
    let chip = if row.linked {
        "linked"
    } else if row.based_on.is_some() {
        "copy · edited"
    } else {
        ""
    };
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
        based_options: texts(&row.based_options),
        based_selected: selected as i32,
        chip: chip.into(),
        relink: !row.linked && row.based_on.is_some(),
    }
}
