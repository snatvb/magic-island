use crate::UsageEntry;
use magic_island_island::usage::UsageReport;

use super::{entry, percent, share_value, stamp, token_count, usd};

pub(super) fn breakdown_rows(
    report: &UsageReport,
    by_model: bool,
    tokens: bool,
) -> Vec<UsageEntry> {
    if by_model {
        return report
            .models
            .iter()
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
            .collect();
    }
    report
        .breakdown
        .iter()
        .map(|day| {
            let money = usd(day.usd);
            let count = token_count(day.processed_tokens);
            entry(
                &stamp(day.start_local, report.period),
                if tokens { &count } else { &money },
                "",
                if tokens { &money } else { &count },
                slint::Color::from_rgb_u8(0, 0, 0),
                false,
            )
        })
        .collect()
}
