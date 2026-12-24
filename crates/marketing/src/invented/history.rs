use chrono::{DateTime, NaiveDate, Utc};
use magic_island_agent_claude::record::ClaudeRecord;
use magic_island_domain::period::day_bounds;
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::{Ledger, LedgerDay, LedgerRow};
use magic_island_pricing::{PriceTable, Speed, TokenUsage};

use super::{BURST_REPLY_SECONDS, GROK, HYDROGEN, OPUS, SONNET, assistant, session_with};

const MILLION: u64 = 1_000_000;
const CATEGORY_SHARES: [f64; 4] = [0.35, 0.30, 0.25, 0.10];
const RECENT_DAYS_SKIPPED: usize = 23;
const RECENT_PROJECTS: [&str; 3] = ["acme-web", "billing-api", "docs-site"];

const HISTORY_FIRST_DAY: (i32, u32, u32) = (2026, 11, 6);
const HISTORY_DAILY_USD: [f64; 29] = [
    72.40, 24.15, 20.40, 64.10, 81.25, 58.70, 69.35, 77.90, 26.60, 21.45, 66.05, 88.30, 52.15,
    74.60, 61.25, 29.90, 23.35, 70.80, 85.10, 57.40, 79.65, 46.20, 27.75, 20.90, 63.45, 90.00,
    68.25, 75.10, 83.55,
];
type Split = [(Provider, &'static str, f64)];

const HISTORY_SPLIT: &Split = &[
    (Provider::Claude, OPUS, 0.55),
    (Provider::Claude, SONNET, 0.30),
    (Provider::OpenCode, SONNET, 0.15),
];
const MACBOOK_SPLIT: &Split = &[
    (Provider::Grok, GROK, 0.14),
    (Provider::Antigravity, HYDROGEN, 0.08),
];

fn history_first_day() -> NaiveDate {
    let (year, month, day) = HISTORY_FIRST_DAY;
    NaiveDate::from_ymd_opt(year, month, day).expect("valid history day")
}

pub fn history_since() -> DateTime<Utc> {
    day_bounds(history_first_day(), &Utc).0
}

fn priced_usage(prices: &PriceTable, model: &str, usd: f64) -> TokenUsage {
    let category = |piece: TokenUsage, share: f64| -> u64 {
        let per_million = prices
            .cost_of_tokens(model, &piece, Speed::Standard, false)
            .unwrap_or_default();
        (usd * share / per_million * MILLION as f64) as u64
    };
    TokenUsage {
        input: category(
            TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[0],
        ),
        output: category(
            TokenUsage {
                output: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[1],
        ),
        cache_read: category(
            TokenUsage {
                cache_read: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[2],
        ),
        cache_write_5m: category(
            TokenUsage {
                cache_write_5m: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[3],
        ),
        ..TokenUsage::default()
    }
}

fn history_row(prices: &PriceTable, provider: Provider, model: &str, spend: f64) -> LedgerRow {
    let usage = priced_usage(prices, model, spend);
    LedgerRow {
        provider,
        session: format!("history-{model}-{provider:?}"),
        model: model.to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: usage,
        unreported: usage,
        reported_usd: 0.0,
    }
}

fn history_day(prices: &PriceTable, split: &Split, date: NaiveDate, usd: f64) -> LedgerDay {
    let (start, end) = day_bounds(date, &Utc);
    LedgerDay {
        rows: split
            .iter()
            .map(|(provider, model, share)| history_row(prices, *provider, model, usd * share))
            .collect(),
        ..LedgerDay::empty(start, end)
    }
}

pub fn ledger(prices: &PriceTable) -> Ledger {
    ledger_of(HISTORY_SPLIT, prices)
}

pub fn macbook_ledger(prices: &PriceTable) -> Ledger {
    ledger_of(MACBOOK_SPLIT, prices)
}

fn ledger_of(split: &Split, prices: &PriceTable) -> Ledger {
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    for (offset, usd) in HISTORY_DAILY_USD.iter().enumerate() {
        let date = history_first_day() + chrono::Days::new(offset as u64);
        ledger.insert(date, history_day(prices, split, date, *usd));
    }
    ledger
}

pub fn recent_sessions(prices: &PriceTable) -> Vec<Session> {
    recent_sessions_of(HISTORY_SPLIT, prices)
}

pub fn macbook_recent_sessions(prices: &PriceTable) -> Vec<Session> {
    recent_sessions_of(MACBOOK_SPLIT, prices)
}

fn recent_sessions_of(split: &Split, prices: &PriceTable) -> Vec<Session> {
    let mut sessions = Vec::new();
    for (offset, usd) in HISTORY_DAILY_USD
        .iter()
        .enumerate()
        .skip(RECENT_DAYS_SKIPPED)
    {
        let date = history_first_day() + chrono::Days::new(offset as u64);
        let noon = day_bounds(date, &Utc).0 + chrono::TimeDelta::hours(12);
        for (index, (provider, model, share)) in split.iter().enumerate() {
            let usage = priced_usage(prices, model, usd * share);
            let id = format!("recent-{offset}-{index}");
            let records = [
                ClaudeRecord::Prompt { at: noon },
                assistant(
                    noon + chrono::TimeDelta::seconds(BURST_REPLY_SECONDS),
                    format!("{id}-reply"),
                    model,
                    true,
                    usage,
                ),
            ];
            sessions.push(session_with(*provider, id, RECENT_PROJECTS[index], records));
        }
    }
    sessions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invented::{STILL_AGENTS, STILL_NOW, at, prices, snapshot, usage_page};

    const CENT: f64 = 0.01;

    pub fn history_total() -> f64 {
        HISTORY_DAILY_USD.iter().sum()
    }

    pub fn recent_total() -> f64 {
        HISTORY_DAILY_USD[RECENT_DAYS_SKIPPED..].iter().sum()
    }

    #[test]
    fn thirty_day_total_is_the_history_plus_today() {
        let prices = prices();
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices);
        let month = snapshot.month_usd.expect("a 30-day total");
        assert!(
            (month - (history_total() + snapshot.today_usd)).abs() < CENT,
            "{month}"
        );
    }

    #[test]
    fn seven_day_total_is_six_stored_days_plus_today() {
        let prices = prices();
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices);
        let week = snapshot.week_usd;
        assert!(
            (week - (recent_total() + snapshot.today_usd)).abs() < CENT,
            "{week}"
        );
    }

    #[test]
    fn seven_day_total_sits_between_today_and_thirty_days() {
        let prices = prices();
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices);
        let month = snapshot.month_usd.expect("a 30-day total");
        assert!(snapshot.today_usd < snapshot.week_usd && snapshot.week_usd < month);
    }

    #[test]
    fn usage_chart_has_thirty_stored_days() {
        let report = usage_page(at(STILL_NOW), &STILL_AGENTS, &prices());
        assert_eq!(report.points.len(), 30);
        assert!(report.complete);
    }
}
