use slint::SharedString;

use crate::usage_window::palette::Palette;
use crate::{UsageAgent, UsageEntry, UsageType};
use magic_island_island::usage::{TypeSplit, UsageReport};
use magic_island_settings::Choice;

use super::machines::MachineShare;
use super::{entry, percent, share_value, token_count, usd};

pub(super) fn agent_rows(report: &UsageReport, tokens: bool) -> Vec<UsageAgent> {
    report
        .providers
        .iter()
        .map(|share| {
            let usage_percent = if tokens {
                share_value(share.processed_tokens, report.processed_tokens)
            } else {
                share.share_percent
            };
            UsageAgent {
                name: SharedString::from(share.provider.name()),
                colour: magic_island_ui_kit::agent_colour::of(share.provider),
                ..amounts(share.usd, share.processed_tokens, usage_percent, tokens)
            }
        })
        .collect()
}

pub(super) fn machine_rows(shares: &[MachineShare], tokens: bool) -> Vec<UsageAgent> {
    let all_usd: f64 = shares.iter().map(|share| share.usd).sum();
    let all_tokens = shares.iter().fold(0_u64, |sum, share| {
        sum.saturating_add(share.processed_tokens)
    });
    shares
        .iter()
        .map(|share| {
            let usage_percent = if tokens {
                share_value(share.processed_tokens, all_tokens)
            } else if all_usd > 0.0 {
                share.usd / all_usd * 100.0
            } else {
                0.0
            };
            UsageAgent {
                name: share.machine.name.as_str().into(),
                machine_icon: share.machine.icon.word().into(),
                ..amounts(share.usd, share.processed_tokens, usage_percent, tokens)
            }
        })
        .collect()
}

fn amounts(dollars: f64, processed_tokens: u64, share: f64, tokens: bool) -> UsageAgent {
    let money = usd(dollars);
    let count = token_count(processed_tokens);
    let share = percent(share);
    let secondary = if tokens {
        format!("{share} · {money}")
    } else {
        format!("{share} · {count} tokens")
    };
    UsageAgent {
        amount: SharedString::from(if tokens { count } else { money }),
        secondary: secondary.into(),
        ..UsageAgent::default()
    }
}

pub(super) fn totals_rows(report: &UsageReport) -> Vec<UsageEntry> {
    let totals = report.tokens;
    let processed = [totals.output, totals.cache_write, totals.cache_read]
        .into_iter()
        .fold(totals.input, u64::saturating_add);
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
    split_rows(&report_split(report), tokens, palette)
}

fn report_split(report: &UsageReport) -> TypeSplit {
    TypeSplit {
        cost: report.cost_by_type,
        tokens: report.tokens,
    }
}

fn type_parts(split: &TypeSplit, tokens: bool) -> Vec<(&'static str, f64)> {
    if tokens {
        vec![
            ("Input", split.tokens.input as f64),
            ("Cache read", split.tokens.cache_read as f64),
            ("Cache write", split.tokens.cache_write as f64),
            ("Output", split.tokens.output as f64),
        ]
    } else {
        vec![
            ("Input", split.cost.input),
            ("Cache read", split.cost.cache_read),
            ("Cache write", split.cost.cache_write),
            ("Output", split.cost.output),
            ("Priced by agent", split.cost.agent_reported),
        ]
    }
}

pub(super) fn split_rows(split: &TypeSplit, tokens: bool, palette: &Palette) -> Vec<UsageType> {
    let parts = type_parts(split, tokens);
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
            UsageType {
                label: SharedString::from(label),
                amount: SharedString::from(
                    if tokens {
                        token_count(part.round() as u64)
                    } else {
                        usd(part)
                    }
                    .as_str(),
                ),
                share: SharedString::from(percent(share(part) * 100.0).as_str()),
                start: begins as f32,
                fraction: share(part) as f32,
                colour: palette.types[index],
            }
        })
        .collect()
}
