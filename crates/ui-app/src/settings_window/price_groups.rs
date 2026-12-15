use magic_island_pricing::{
    PriceLookup, PriceOverride, PriceSettings, PriceTable, SYNTHETIC, suggest_group_name,
};

use super::price_rows::{PriceRow, RowContext, Source};

pub(super) fn folded_members(settings: &PriceSettings, resolving: &PriceTable) -> Vec<String> {
    resolving
        .grouped_members()
        .filter(|(member, _)| !settings.prices.contains_key(*member))
        .map(|(member, _)| member.clone())
        .collect()
}

pub(super) fn build_group_row(
    name: &str,
    settings: &PriceSettings,
    context: &RowContext<'_>,
) -> PriceRow {
    let members: Vec<String> = context
        .resolving
        .group_members(name)
        .map(str::to_string)
        .collect();
    let entry = settings.prices.get(name);
    let priced_by_agent = entry.is_none()
        && matches!(context.table.builtin_lookup(name), PriceLookup::Unknown)
        && members
            .iter()
            .any(|member| context.reported.contains(member));
    let unpriced = entry.is_none()
        && matches!(context.table.builtin_lookup(name), PriceLookup::Unknown)
        && !priced_by_agent;
    let parts = match entry {
        Some(PriceOverride::Custom { price, .. }) => {
            super::price_rows::custom_parts(name, price, context)
        }
        Some(PriceOverride::Linked { model }) => super::price_rows::linked_parts(model, context),
        None => super::price_rows::built_in_parts(name, priced_by_agent, context),
    };
    let member_options: Vec<String> = context
        .models_seen
        .iter()
        .filter(|model| *model != SYNTHETIC && !members.contains(model))
        .cloned()
        .collect();
    PriceRow {
        model: name.to_string(),
        source: Source::Grouped,
        builtin: parts.builtin,
        unpriced,
        priced_by_agent,
        added: false,
        removable: true,
        fields: parts.fields,
        long_context: parts.long_context,
        tier_threshold: parts.tier_threshold,
        tier_fields: parts.tier_fields,
        based_options: Vec::new(),
        members,
        member_options,
        joining: false,
    }
}

pub(super) fn member_count_tag(name: &str, count: usize) -> String {
    let members = if count == 1 { "member" } else { "members" };
    format!("{name} · {count} {members}")
}

pub(super) fn new_group_name(model: &str) -> String {
    suggest_group_name(&[model.to_string()])
}
