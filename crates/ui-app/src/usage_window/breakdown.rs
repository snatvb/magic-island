use slint::{Model, SharedString, VecModel};

use crate::{AppWindow, UsageEntry};
use magic_island_domain::session::Provider;
use magic_island_island::usage::{ModelShare, TimeShare, TypeSplit, UsageReport};
use magic_island_ui_kit::agent_colour::{self, ModelShades, Rgb};

use super::{entry, hide_row_tip, model, percent, share_value, stamp, state, token_count, usd};

const ALL: &str = "All";

pub(super) struct BreakdownQuery<'a> {
    pub(super) search: &'a str,
    pub(super) harness: Option<Provider>,
}

pub(super) enum RowOrigin {
    Model {
        colour: slint::Color,
        share_percent: f64,
    },
    Day,
}

pub(super) struct SourceRow {
    pub(super) label: String,
    pub(super) origin: RowOrigin,
    pub(super) usd: f64,
    pub(super) processed_tokens: u64,
    pub(super) split: TypeSplit,
}

pub(super) fn show(window: &AppWindow, report: &UsageReport) {
    hide_row_tip(window);
    let rows = shown_rows(window, report);
    state(window).set_breakdown(model(rows));
}

pub(super) fn update(window: &AppWindow, report: &UsageReport) {
    let rows = shown_rows(window, report);
    let shown = state(window).get_breakdown();
    let Some(shown) = shown.as_any().downcast_ref::<VecModel<UsageEntry>>() else {
        state(window).set_breakdown(model(rows));
        return;
    };
    while shown.row_count() > rows.len() {
        shown.remove(shown.row_count() - 1);
    }
    for (index, row) in rows.into_iter().enumerate() {
        if index < shown.row_count() {
            shown.set_row_data(index, row);
        } else {
            shown.push(row);
        }
    }
}

pub(super) fn keep_harness(window: &AppWindow, report: &UsageReport) {
    let index = state(window).get_breakdown_harness_index();
    let chosen = usize::try_from(index)
        .ok()
        .and_then(|index| state(window).get_breakdown_harnesses().row_data(index));
    let place = harness_options(report)
        .iter()
        .position(|provider| chosen.as_ref().is_some_and(|name| name == provider.name()))
        .map_or(0, |place| place + 1);
    state(window).set_breakdown_harness_index(i32::try_from(place).unwrap_or_default());
}

fn shown_rows(window: &AppWindow, report: &UsageReport) -> Vec<UsageEntry> {
    let harnesses = harness_options(report);
    let index = state(window)
        .get_breakdown_harness_index()
        .clamp(0, harnesses.len() as i32);
    state(window).set_breakdown_harness_index(index);
    let mut options = vec![SharedString::from(ALL)];
    options.extend(
        harnesses
            .iter()
            .map(|provider| SharedString::from(provider.name())),
    );
    state(window).set_breakdown_harnesses(model(options));
    let search = state(window).get_breakdown_search();
    let by_model = state(window).get_breakdown_choice() == 0;
    let tokens = state(window).get_tab() == 1;
    let query = BreakdownQuery {
        search: search.as_str(),
        harness: harness_at(report, index),
    };
    let rows = breakdown_rows(report, by_model, tokens, &query);
    let had_rows = if by_model {
        !report.models.is_empty()
    } else {
        !report.breakdown.is_empty()
    };
    let empty =
        rows.is_empty() && had_rows && (!query.search.is_empty() || query.harness.is_some());
    state(window).set_breakdown_empty(empty);
    rows
}

pub(super) fn shown_row(
    window: &AppWindow,
    report: &UsageReport,
    index: usize,
) -> Option<SourceRow> {
    let search = state(window).get_breakdown_search();
    let query = BreakdownQuery {
        search: search.as_str(),
        harness: harness_at(report, state(window).get_breakdown_harness_index()),
    };
    source_rows(report, state(window).get_breakdown_choice() == 0, &query).nth(index)
}

fn harness_options(report: &UsageReport) -> Vec<Provider> {
    report
        .providers
        .iter()
        .map(|share| share.provider)
        .collect()
}

fn harness_at(report: &UsageReport, index: i32) -> Option<Provider> {
    let position = usize::try_from(index).ok()?.checked_sub(1)?;
    report.providers.get(position).map(|share| share.provider)
}

pub(super) fn breakdown_rows(
    report: &UsageReport,
    by_model: bool,
    tokens: bool,
    query: &BreakdownQuery,
) -> Vec<UsageEntry> {
    source_rows(report, by_model, query)
        .map(|row| row_entry(report, &row, tokens))
        .collect()
}

pub(super) fn source_rows<'a>(
    report: &'a UsageReport,
    by_model: bool,
    query: &BreakdownQuery,
) -> Box<dyn Iterator<Item = SourceRow> + 'a> {
    let needle = query.search.to_lowercase();
    let harness = query.harness;
    if by_model {
        let mut shades = ModelShades::default();
        Box::new(
            report
                .models
                .iter()
                .map(move |share| (share, shades.take(share.provider)))
                .filter(move |(share, _)| harness.is_none_or(|harness| share.provider == harness))
                .filter(move |(share, _)| {
                    needle.is_empty() || share.label.to_lowercase().contains(&needle)
                })
                .map(|(share, shade)| model_source(share, shade)),
        )
    } else {
        Box::new(
            report
                .breakdown
                .iter()
                .filter_map(move |day| day_source(report, day, harness, &needle)),
        )
    }
}

fn model_source(share: &ModelShare, shade: Rgb) -> SourceRow {
    SourceRow {
        label: share.label.clone(),
        origin: RowOrigin::Model {
            colour: agent_colour::colour(shade),
            share_percent: share.share_percent,
        },
        usd: share.usd,
        processed_tokens: share.processed_tokens,
        split: share.split,
    }
}

fn day_source(
    report: &UsageReport,
    day: &TimeShare,
    harness: Option<Provider>,
    needle: &str,
) -> Option<SourceRow> {
    let label = stamp(day.start_local, report.period);
    if !needle.is_empty() && !label.to_lowercase().contains(needle) {
        return None;
    }
    let Some(harness) = harness else {
        return Some(SourceRow {
            label,
            origin: RowOrigin::Day,
            usd: day.usd,
            processed_tokens: day.processed_tokens,
            split: day.split,
        });
    };
    let point = report
        .points
        .iter()
        .find(|point| point.start == day.start)?;
    let usage = point
        .providers
        .as_ref()?
        .iter()
        .find(|usage| usage.provider == harness)?;
    Some(SourceRow {
        label,
        origin: RowOrigin::Day,
        usd: usage.usd,
        processed_tokens: usage.processed_tokens,
        split: usage.split,
    })
}

fn row_entry(report: &UsageReport, row: &SourceRow, tokens: bool) -> UsageEntry {
    let money = usd(row.usd);
    let count = token_count(row.processed_tokens);
    let amount = if tokens { &count } else { &money };
    let last = if tokens { &money } else { &count };
    match row.origin {
        RowOrigin::Model {
            colour,
            share_percent,
        } => {
            let share_text = percent(if tokens {
                share_value(row.processed_tokens, report.processed_tokens)
            } else {
                share_percent
            });
            entry(&row.label, amount, &share_text, last, colour, true)
        }
        RowOrigin::Day => entry(
            &row.label,
            amount,
            "",
            last,
            slint::Color::from_rgb_u8(0, 0, 0),
            false,
        ),
    }
}
