use slint::SharedString;

use crate::{AppWindow, UsageEntry};
use magic_island_domain::session::Provider;
use magic_island_island::usage::UsageReport;

use super::{entry, model, percent, share_value, stamp, state, token_count, usd};

const ALL: &str = "All";

pub(super) struct BreakdownQuery<'a> {
    pub(super) search: &'a str,
    pub(super) harness: Option<Provider>,
}

pub(super) fn show(window: &AppWindow, report: &UsageReport) {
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
    let harness = (index > 0).then(|| harnesses[index as usize - 1]);
    let search = state(window).get_breakdown_search();
    let by_model = state(window).get_breakdown_choice() == 0;
    let tokens = state(window).get_tab() == 1;
    let query = BreakdownQuery {
        search: search.as_str(),
        harness,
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
    state(window).set_breakdown(model(rows));
}

fn harness_options(report: &UsageReport) -> Vec<Provider> {
    report
        .providers
        .iter()
        .map(|share| share.provider)
        .collect()
}

pub(super) fn breakdown_rows(
    report: &UsageReport,
    by_model: bool,
    tokens: bool,
    query: &BreakdownQuery,
) -> Vec<UsageEntry> {
    let needle = query.search.to_lowercase();
    if by_model {
        model_rows(report, tokens, query, &needle)
    } else {
        day_rows(report, tokens, query, &needle)
    }
}

fn model_rows(
    report: &UsageReport,
    tokens: bool,
    query: &BreakdownQuery,
    needle: &str,
) -> Vec<UsageEntry> {
    report
        .models
        .iter()
        .filter(|share| {
            query
                .harness
                .is_none_or(|harness| share.provider == harness)
        })
        .filter(|share| needle.is_empty() || share.label.to_lowercase().contains(needle))
        .map(|share| {
            let money = usd(share.usd);
            let count = token_count(share.processed_tokens);
            let share_text = percent(if tokens {
                share_value(share.processed_tokens, report.processed_tokens)
            } else {
                share.share_percent
            });
            entry(
                &share.label,
                if tokens { &count } else { &money },
                &share_text,
                if tokens { &money } else { &count },
                magic_island_ui_kit::agent_colour::of(share.provider),
                true,
            )
        })
        .collect()
}

fn day_rows(
    report: &UsageReport,
    tokens: bool,
    query: &BreakdownQuery,
    needle: &str,
) -> Vec<UsageEntry> {
    report
        .breakdown
        .iter()
        .filter_map(|day| {
            let leading = stamp(day.start_local, report.period);
            if !needle.is_empty() && !leading.to_lowercase().contains(needle) {
                return None;
            }
            let (day_usd, day_tokens) = match query.harness {
                None => (day.usd, day.processed_tokens),
                Some(harness) => {
                    let point = report
                        .points
                        .iter()
                        .find(|point| point.start == day.start)?;
                    let usage = point
                        .providers
                        .as_ref()?
                        .iter()
                        .find(|usage| usage.provider == harness)?;
                    (usage.usd, usage.processed_tokens)
                }
            };
            let money = usd(day_usd);
            let count = token_count(day_tokens);
            Some(entry(
                &leading,
                if tokens { &count } else { &money },
                "",
                if tokens { &money } else { &count },
                slint::Color::from_rgb_u8(0, 0, 0),
                false,
            ))
        })
        .collect()
}
