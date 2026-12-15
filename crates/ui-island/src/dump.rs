use std::collections::BTreeSet;
use std::fmt::Write as _;

use chrono::{DateTime, SecondsFormat, Utc};

use magic_island_island::{Collapsed, IslandSnapshot, SessionRow, Share};
use magic_island_pricing::money::format_usd;
use magic_island_settings::{Choice, LimitRingMode, OuterRing, SpeedWindow};

use crate::bridge;

mod limit;
use limit::{render_bars, render_rings};

pub fn render_snapshot(
    snapshot: &IslandSnapshot,
    mode: LimitRingMode,
    outer: OuterRing,
    island_window: SpeedWindow,
) -> String {
    let mut text = String::new();
    match &snapshot.collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        } => {
            let providers = providers
                .iter()
                .map(|provider| provider.key())
                .collect::<Vec<&str>>()
                .join(",");
            let _ = writeln!(
                text,
                "collapsed running {providers} count={count} total={}",
                format_usd(*total_usd)
            );
        }
        Collapsed::Idle { usd } => {
            let _ = writeln!(text, "collapsed idle today={}", bridge::usd_text(*usd));
        }
    }
    for row in &snapshot.rows {
        render_row(&mut text, "row", row);
        for child in &row.children {
            render_row(&mut text, "  sub", child);
        }
    }
    render_bars(&mut text, &snapshot.limit_groups);
    render_rings(&mut text, snapshot, mode, outer);
    let _ = writeln!(
        text,
        "tps {} window={} combined={}",
        snapshot
            .live_tokens_per_second
            .map_or_else(|| "-".to_string(), |speed| format!("{speed:.1}")),
        island_window.word(),
        snapshot
            .combined
            .map_or_else(|| "-".to_string(), |speed| format!("{speed:.1}")),
    );
    let _ = writeln!(text, "today {}", format_usd(snapshot.today_usd));
    let _ = writeln!(text, "week {}", format_usd(snapshot.week_usd));
    match snapshot.month_usd {
        Some(usd) => {
            let _ = writeln!(text, "month {}", format_usd(usd));
        }
        None => {
            let _ = writeln!(text, "month {}", bridge::UNKNOWN_TOTAL);
        }
    }
    let _ = writeln!(text, "models {}", join_shares(&snapshot.week_models));
    let _ = writeln!(text, "agents {}", join_shares(&snapshot.week_agents));
    let _ = writeln!(
        text,
        "model_tokens {}",
        join_token_shares(&snapshot.week_models)
    );
    let _ = writeln!(
        text,
        "agent_tokens {}",
        join_token_shares(&snapshot.week_agents)
    );
    let _ = writeln!(text, "unpriced {}", join_models(&snapshot.unpriced_models));
    let _ = writeln!(text, "seen {}", join_models(&snapshot.models_seen));
    text
}

fn render_row(text: &mut String, label: &str, row: &SessionRow) {
    let state = if row.running_since.is_some() {
        "running"
    } else {
        "idle"
    };
    let model = if row.model.is_empty() {
        "-"
    } else {
        row.model.as_str()
    };
    let speed = row
        .tokens_per_second
        .map_or_else(String::new, |speed| format!(" tps={speed:.1}"));
    let _ = writeln!(
        text,
        "{label} {} {state} since={} last={} cost={} model={model} name={}{speed}",
        row.provider.key(),
        time_text(row.running_since),
        time_text(row.last_activity),
        format_usd(row.cost_usd),
        row.name,
    );
}

fn time_text(at: Option<DateTime<Utc>>) -> String {
    match at {
        Some(at) => at.to_rfc3339_opts(SecondsFormat::Secs, true),
        None => "-".to_string(),
    }
}

fn join_models(models: &BTreeSet<String>) -> String {
    if models.is_empty() {
        "-".to_string()
    } else {
        models
            .iter()
            .map(String::as_str)
            .collect::<Vec<&str>>()
            .join(",")
    }
}

fn join_shares(shares: &[Share]) -> String {
    let paid: Vec<&Share> = shares.iter().filter(|share| share.usd > 0.0).collect();
    if paid.is_empty() {
        return "-".to_string();
    }
    paid.iter()
        .map(|share| format!("{}={}", share.label, format_usd(share.usd)))
        .collect::<Vec<String>>()
        .join(",")
}

fn join_token_shares(shares: &[Share]) -> String {
    let mut counted: Vec<&Share> = shares.iter().filter(|share| share.tokens > 0).collect();
    if counted.is_empty() {
        return "-".to_string();
    }
    counted.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.label.cmp(&b.label)));
    counted
        .iter()
        .map(|share| format!("{}={}", share.label, bridge::token_amount(share.tokens)))
        .collect::<Vec<String>>()
        .join(",")
}

#[cfg(test)]
mod tests;
