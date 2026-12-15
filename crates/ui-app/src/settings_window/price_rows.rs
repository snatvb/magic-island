use std::collections::BTreeSet;
use std::rc::Rc;

use magic_island_pricing::{
    ModelPrice, PriceLookup, PriceOverride, PriceSettings, PriceTable, SYNTHETIC, TokenUsage,
};
use slint::{ModelRc, SharedString, VecModel};

use super::FIELDS;
use super::price_format::{
    PRICED_BY_AGENT, builtin_fields, builtin_text, linked_text, origin_text, own_price_text,
    price_texts, target_line, tier_texts, untiered_texts,
};
use super::price_groups::{build_group_row, folded_members, member_count_tag, new_group_name};
use crate::{PriceRowView, PriceSource as ViewSource, TagTone};

const NO_PRICE: &str = "—";

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    BuiltIn,
    Custom { origin: Option<String> },
    Linked { target: String },
    Grouped,
}

impl Source {
    pub fn origin(&self) -> Option<&str> {
        match self {
            Source::BuiltIn => None,
            Source::Custom { origin } => origin.as_deref(),
            Source::Linked { target } => Some(target),
            Source::Grouped => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PriceRow {
    pub model: String,
    pub source: Source,
    pub builtin: String,
    pub unpriced: bool,
    pub priced_by_agent: bool,
    pub added: bool,
    pub removable: bool,
    pub fields: [String; FIELDS],
    pub long_context: bool,
    pub tier_threshold: String,
    pub tier_fields: [String; FIELDS],
    pub based_options: Vec<String>,
    pub members: Vec<String>,
    pub member_options: Vec<String>,
    pub joining: bool,
}

pub(super) struct RowContext<'a> {
    pub table: &'a PriceTable,
    pub resolving: &'a PriceTable,
    pub reported: &'a BTreeSet<String>,
    pub models_seen: &'a BTreeSet<String>,
    pub snapshot_arrived: bool,
}

#[cfg(test)]
pub fn price_rows(
    models_seen: &BTreeSet<String>,
    settings: &PriceSettings,
    table: &PriceTable,
    reported: &BTreeSet<String>,
) -> Vec<PriceRow> {
    price_rows_with_snapshot(models_seen, settings, table, reported, true)
}

pub fn price_rows_with_snapshot(
    models_seen: &BTreeSet<String>,
    settings: &PriceSettings,
    table: &PriceTable,
    reported: &BTreeSet<String>,
    snapshot_arrived: bool,
) -> Vec<PriceRow> {
    let mut resolving = table.clone();
    resolving.set_price_settings(settings.clone());
    let context = RowContext {
        table,
        resolving: &resolving,
        reported,
        models_seen,
        snapshot_arrived,
    };
    let folded: BTreeSet<String> = folded_members(settings, &resolving).into_iter().collect();
    let group_names: BTreeSet<&str> = resolving.group_names().collect();
    let models: BTreeSet<&String> = models_seen
        .iter()
        .chain(settings.prices.keys())
        .filter(|model| {
            *model != SYNTHETIC && !folded.contains(*model) && !group_names.contains(model.as_str())
        })
        .collect();
    let mut rows: Vec<PriceRow> = models
        .into_iter()
        .map(|model| build_row(model, settings.prices.get(model), &context))
        .collect();
    for name in resolving.group_names() {
        rows.push(build_group_row(name, settings, &context));
    }
    rows.sort_by(|left, right| (!left.unpriced, &left.model).cmp(&(!right.unpriced, &right.model)));
    refresh_based_options(&mut rows, &resolving);
    rows
}

pub(super) struct Parts {
    pub builtin: String,
    pub fields: [String; FIELDS],
    pub long_context: bool,
    pub tier_threshold: String,
    pub tier_fields: [String; FIELDS],
}

pub(super) fn built_in_parts(
    model: &str,
    priced_by_agent: bool,
    context: &RowContext<'_>,
) -> Parts {
    let lookup = context.table.builtin_lookup(model);
    let builtin = if priced_by_agent {
        PRICED_BY_AGENT.to_string()
    } else {
        builtin_text(context.table, model, &lookup)
    };
    let fields = builtin_fields(&lookup);
    let builtin_tier = context.table.builtin_tier(model);
    let (tier_threshold, tier_fields) = builtin_tier
        .as_ref()
        .map(tier_texts)
        .unwrap_or_else(untiered_texts);
    Parts {
        builtin,
        fields,
        long_context: builtin_tier.is_some(),
        tier_threshold,
        tier_fields,
    }
}

pub(super) fn custom_parts(model: &str, price: &ModelPrice, context: &RowContext<'_>) -> Parts {
    let builtin = own_price_text(price);
    let fields = price_texts(price);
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
    Parts {
        builtin,
        fields,
        long_context,
        tier_threshold,
        tier_fields,
    }
}

pub(super) fn linked_parts(target: &str, context: &RowContext<'_>) -> Parts {
    let lookup = context.resolving.lookup(target, &TokenUsage::default());
    let base = context.resolving.base_price(target);
    let builtin = linked_text(target, &lookup, base.as_ref());
    let fields = base
        .as_ref()
        .map(price_texts)
        .unwrap_or_else(|| [""; FIELDS].map(str::to_string));
    let (long_context, tier_threshold, tier_fields) = match base
        .as_ref()
        .and_then(|price| price.long_context.as_deref())
    {
        Some(tier) => {
            let (threshold, fields) = tier_texts(tier);
            (true, threshold, fields)
        }
        None => {
            let (threshold, fields) = untiered_texts();
            (false, threshold, fields)
        }
    };
    Parts {
        builtin,
        fields,
        long_context,
        tier_threshold,
        tier_fields,
    }
}

fn has_no_price(model: &str, entry: Option<&PriceOverride>, context: &RowContext<'_>) -> bool {
    let no_price_yet = match entry {
        None => true,
        Some(PriceOverride::Custom { .. }) => false,
        Some(PriceOverride::Linked { model: target }) => matches!(
            context.resolving.lookup(target, &TokenUsage::default()),
            PriceLookup::Unknown
        ),
    };
    no_price_yet
        && matches!(context.table.builtin_lookup(model), PriceLookup::Unknown)
        && !context.reported.contains(model)
}

pub(super) fn build_row(
    model: &str,
    entry: Option<&PriceOverride>,
    context: &RowContext<'_>,
) -> PriceRow {
    let removable = context.snapshot_arrived && !context.models_seen.contains(model);
    let priced_by_agent = entry.is_none()
        && matches!(context.table.builtin_lookup(model), PriceLookup::Unknown)
        && context.reported.contains(model);
    let unpriced = has_no_price(model, entry, context);
    let (source, parts) = match entry {
        None => (
            Source::BuiltIn,
            built_in_parts(model, priced_by_agent, context),
        ),
        Some(PriceOverride::Custom { price, based_on }) => (
            Source::Custom {
                origin: based_on.clone(),
            },
            custom_parts(model, price, context),
        ),
        Some(PriceOverride::Linked { model: target }) => (
            Source::Linked {
                target: target.clone(),
            },
            linked_parts(target, context),
        ),
    };
    PriceRow {
        model: model.to_string(),
        source,
        builtin: parts.builtin,
        unpriced,
        priced_by_agent,
        added: false,
        removable,
        fields: parts.fields,
        long_context: parts.long_context,
        tier_threshold: parts.tier_threshold,
        tier_fields: parts.tier_fields,
        based_options: Vec::new(),
        members: Vec::new(),
        member_options: Vec::new(),
        joining: false,
    }
}

pub(super) fn apply_link(row: &mut PriceRow, target: &str, context: &RowContext<'_>) {
    let entry = PriceOverride::Linked {
        model: target.to_string(),
    };
    let mut fresh = build_row(&row.model, Some(&entry), context);
    fresh.added = row.added;
    *row = fresh;
}

pub(super) fn apply_builtin(row: &mut PriceRow, context: &RowContext<'_>) {
    let mut fresh = build_row(&row.model, None, context);
    fresh.added = row.added;
    *row = fresh;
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
    let empty = BTreeSet::new();
    let context = RowContext {
        table,
        resolving: table,
        reported: &empty,
        models_seen: &empty,
        snapshot_arrived: false,
    };
    let mut row = build_row(model, None, &context);
    row.source = Source::Custom { origin: None };
    row.added = true;
    row.removable = true;
    Ok(row)
}

pub fn refresh_based_options(rows: &mut [PriceRow], resolving: &PriceTable) {
    let offered = resolving.offered_models(rows.iter().map(|row| row.model.as_str()));
    for row in rows.iter_mut() {
        row.based_options = options_for(row, &offered);
    }
}

fn options_for(row: &PriceRow, offered: &BTreeSet<String>) -> Vec<String> {
    let mut options: Vec<String> = offered
        .iter()
        .filter(|model| **model != row.model && !row.members.contains(model))
        .cloned()
        .collect();
    if let Some(target) = row.source.origin() {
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

fn link_broken(source: &Source, resolving: &PriceTable) -> bool {
    match source {
        Source::Linked { target } => {
            matches!(
                resolving.lookup(target, &TokenUsage::default()),
                PriceLookup::Unknown
            )
        }
        _ => false,
    }
}

fn target_text(source: &Source, resolving: &PriceTable) -> String {
    match source {
        Source::Linked { target } => {
            let lookup = resolving.lookup(target, &TokenUsage::default());
            let base = resolving.base_price(target);
            target_line(&lookup, base.as_ref())
        }
        _ => String::new(),
    }
}

fn builtin_view_text(row: &PriceRow, table: &PriceTable) -> String {
    if row.priced_by_agent {
        return PRICED_BY_AGENT.to_string();
    }
    builtin_text(table, &row.model, &table.builtin_lookup(&row.model))
}

fn price_column(row: &PriceRow, broken: bool, index: usize) -> String {
    if row.unpriced || row.priced_by_agent || broken {
        return NO_PRICE.to_string();
    }
    row.fields[index].clone()
}

fn tag_and_tone(row: &PriceRow, broken: bool, table: &PriceTable) -> (String, TagTone) {
    match &row.source {
        Source::Linked { target } => {
            let tone = if broken { TagTone::Warn } else { TagTone::Link };
            (format!("= {target}"), tone)
        }
        Source::Custom { .. } => ("custom".to_string(), TagTone::Own),
        Source::Grouped => (member_count_tag("group", row.members.len()), TagTone::Own),
        Source::BuiltIn => {
            if row.priced_by_agent {
                return ("agent".to_string(), TagTone::Plain);
            }
            if row.unpriced {
                return ("no price".to_string(), TagTone::Warn);
            }
            if matches!(table.builtin_lookup(&row.model), PriceLookup::Free) {
                return ("free".to_string(), TagTone::Plain);
            }
            ("built-in".to_string(), TagTone::Plain)
        }
    }
}

const SOURCE_SEGMENTS: [(ViewSource, &str); 4] = [
    (ViewSource::BuiltIn, "Built-in"),
    (ViewSource::Custom, "Custom"),
    (ViewSource::SameAs, "Same as"),
    (ViewSource::SameGroup, "Same model"),
];

pub(super) fn segment_labels() -> ModelRc<SharedString> {
    let labels: Vec<SharedString> = SOURCE_SEGMENTS
        .iter()
        .map(|(_source, label)| SharedString::from(*label))
        .collect();
    ModelRc::from(Rc::new(VecModel::from(labels)))
}

pub(super) fn source_at(segment: i32) -> Option<ViewSource> {
    let index = usize::try_from(segment).ok()?;
    SOURCE_SEGMENTS.get(index).map(|(source, _label)| *source)
}

fn segment_of(source: ViewSource) -> i32 {
    let index = SOURCE_SEGMENTS
        .iter()
        .position(|(candidate, _label)| *candidate == source)
        .unwrap_or_default();
    i32::try_from(index).unwrap_or_default()
}

fn view_source(source: &Source) -> ViewSource {
    match source {
        Source::BuiltIn => ViewSource::BuiltIn,
        Source::Custom { .. } => ViewSource::Custom,
        Source::Linked { .. } => ViewSource::SameAs,
        Source::Grouped => ViewSource::SameGroup,
    }
}

pub(super) fn join_option_labels(resolving: &PriceTable) -> Vec<String> {
    resolving
        .group_names()
        .map(|name| member_count_tag(name, resolving.group_members(name).count()))
        .collect()
}

pub(super) fn join_option_names(resolving: &PriceTable) -> Vec<String> {
    resolving.group_names().map(str::to_string).collect()
}

pub(super) fn row_view(
    row: &PriceRow,
    error: &str,
    open: bool,
    table: &PriceTable,
    resolving: &PriceTable,
) -> PriceRowView {
    let options = row.based_options.clone();
    let selected = row
        .source
        .origin()
        .and_then(|target| options.iter().position(|option| option == target))
        .unwrap_or(0);
    let broken = link_broken(&row.source, resolving);
    let (tag, tag_tone) = tag_and_tone(row, broken, table);
    let origin_text = match &row.source {
        Source::Custom {
            origin: Some(target),
        } => origin_text(target),
        _ => String::new(),
    };
    let segment = if row.joining {
        segment_of(ViewSource::SameGroup)
    } else {
        segment_of(view_source(&row.source))
    };
    PriceRowView {
        model: row.model.as_str().into(),
        open,
        source: view_source(&row.source),
        segment,
        input_price: price_column(row, broken, 0).into(),
        output_price: price_column(row, broken, 1).into(),
        tag: tag.into(),
        tag_tone,
        builtin_text: builtin_view_text(row, table).into(),
        target_options: texts(&options),
        target_selected: selected as i32,
        target_text: target_text(&row.source, resolving).into(),
        origin: matches!(row.source, Source::Custom { origin: Some(_) }),
        origin_text: origin_text.into(),
        fields: texts(&row.fields),
        long_context: row.long_context,
        tier_threshold: row.tier_threshold.as_str().into(),
        tier_fields: texts(&row.tier_fields),
        error: error.into(),
        removable: row.removable,
        members: texts(&row.members),
        member_options: texts(&row.member_options),
        joining: row.joining,
        join_options: texts(&join_option_labels(resolving)),
        join_suggested: new_group_name(&row.model).into(),
    }
}
