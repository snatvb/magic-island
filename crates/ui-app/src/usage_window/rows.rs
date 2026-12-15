use slint::SharedString;

use crate::usage_window::palette::Palette;
use crate::{UsageAgent, UsageEntry, UsageType};
use magic_island_island::usage::UsageReport;

use super::{entry, percent, share_value, token_count, usd};

pub(super) fn agent_rows(report: &UsageReport, tokens: bool) -> Vec<UsageAgent> {
    report
        .providers
        .iter()
        .map(|share| {
            let money = usd(share.usd);
            let count = token_count(share.processed_tokens);
            let usage_percent = percent(if tokens {
                share_value(share.processed_tokens, report.processed_tokens)
            } else {
                share.share_percent
            });
            UsageAgent {
                name: SharedString::from(share.provider.name()),
                amount: SharedString::from(if tokens { &count } else { &money }.as_str()),
                secondary: SharedString::from(
                    if tokens {
                        format!("{usage_percent} · {money}")
                    } else {
                        format!("{usage_percent} · {count} tokens")
                    }
                    .as_str(),
                ),
                colour: magic_island_ui_kit::agent_colour::of(share.provider),
            }
        })
        .collect()
}

pub(super) fn totals_rows(report: &UsageReport) -> Vec<UsageEntry> {
    let totals = report.tokens;
    let processed = totals.input + totals.output + totals.cache_write + totals.cache_read;
    [
        ("Processed tokens", token_count(processed)),
        ("Cached input", token_count(totals.cache_read)),
        ("Uncached input", token_count(totals.input)),
        ("Cache write", token_count(totals.cache_write)),
        ("Output", token_count(totals.output)),
        ("Cache savings", usd(report.cache_savings_usd)),
    ]
    .map(|(label, amount)| {
        entry(
            label,
            &amount,
            "",
            "",
            slint::Color::from_rgb_u8(0, 0, 0),
            false,
        )
    })
    .into_iter()
    .collect()
}

pub(super) fn type_rows(report: &UsageReport, tokens: bool, palette: &Palette) -> Vec<UsageType> {
    let parts: Vec<(&str, f64)> = if tokens {
        vec![
            ("Input", report.tokens.input as f64),
            ("Cache read", report.tokens.cache_read as f64),
            ("Cache write", report.tokens.cache_write as f64),
            ("Output", report.tokens.output as f64),
        ]
    } else {
        vec![
            ("Input", report.cost_by_type.input),
            ("Cache read", report.cost_by_type.cache_read),
            ("Cache write", report.cost_by_type.cache_write),
            ("Output", report.cost_by_type.output),
            ("Priced by agent", report.cost_by_type.agent_reported),
        ]
    };
    let total = parts.iter().map(|(_, part)| *part).sum::<f64>();
    let share = |part: f64| if total > 0.0 { part / total } else { 0.0 };
    let mut start = 0.0;
    parts
        .into_iter()
        .enumerate()
        .filter(|(_, (_, part))| *part > 0.0)
        .map(|(index, (label, part))| {
            let begins = start;
            start += share(part);
            (index, label, part, begins)
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(index, label, part, begins)| UsageType {
            label: SharedString::from(label),
            amount: SharedString::from(
                if tokens {
                    token_count(part.round() as u64)
                } else {
                    usd(part)
                }
                .as_str(),
            ),
            start: begins as f32,
            fraction: share(part) as f32,
            colour: palette.types[index],
        })
        .collect()
}
