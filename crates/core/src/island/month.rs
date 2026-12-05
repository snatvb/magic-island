use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use crate::ledger::{Ledger, LedgerRow, day_bounds, row_cost, summarize_day};
use crate::pricing::PriceTable;
use crate::session::{Provider, Session};

use crate::model_name::short_model;

use super::{IslandSnapshot, add_days, sorted_shares};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub since: DateTime<Utc>,
    pub whole: bool,
}

#[cfg(test)]
thread_local! {
    static SUMMARIZE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn fill_month<'a, Tz: TimeZone>(
    snapshot: &mut IslandSnapshot,
    sessions: impl Iterator<Item = &'a Session>,
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    now: DateTime<Utc>,
    tz: &Tz,
) {
    let today = now.with_timezone(tz).date_naive();
    let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
    let sessions: Vec<&Session> = sessions.collect();
    let mut total = 0.0;
    let mut models: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut agents: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut incomplete = false;
    for offset in 0..LEDGER_MONTH_DAYS {
        let date = add_days(window_start, offset);
        let Some(rows) = day_rows(&sessions, ledger, prices, memory, date, today, tz) else {
            incomplete = true;
            break;
        };
        for row in &rows {
            let usd = row_cost(prices, row);
            let tokens = row.tokens.work_tokens();
            total += usd;
            let model = models.entry(short_model(prices, &row.model)).or_default();
            model.0 += usd;
            model.1 += tokens;
            let agent = agents
                .entry(provider_label(row.provider).to_string())
                .or_default();
            agent.0 += usd;
            agent.1 += tokens;
        }
    }
    if incomplete {
        snapshot.month_usd = None;
        snapshot.month_models.clear();
        snapshot.month_agents.clear();
        return;
    }
    snapshot.month_usd = Some(total);
    snapshot.month_models = sorted_shares(models);
    snapshot.month_agents = sorted_shares(agents);
}

pub(crate) fn day_rows<Tz: TimeZone>(
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    date: NaiveDate,
    today: NaiveDate,
    tz: &Tz,
) -> Option<Vec<LedgerRow>> {
    let (start, end) = day_bounds(date, tz);
    if let Some(day) = ledger.stored_day(date, tz) {
        return Some(day.rows.clone());
    }
    #[cfg(test)]
    SUMMARIZE_CALLS.with(|calls| calls.set(calls.get() + 1));
    if date < today && (start < memory.since || !memory.whole) {
        return None;
    }
    Some(summarize_day(sessions.iter().copied(), prices, start, end).rows)
}

fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::OpenCode => "OpenCode",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerSyncPlan {
    pub memory_forget: DateTime<Utc>,
    pub ledger_prune_before: NaiveDate,
    pub capture_dates: Vec<NaiveDate>,
    pub backfill_dates: Vec<NaiveDate>,
}

pub fn ledger_sync_plan<Tz: TimeZone>(
    now: DateTime<Utc>,
    tz: &Tz,
    ledger: &Ledger,
    memory_since: DateTime<Utc>,
    memory_floor: DateTime<Utc>,
    running_turns: &[DateTime<Utc>],
    memory_whole: bool,
) -> LedgerSyncPlan {
    let today = now.with_timezone(tz).date_naive();
    let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
    let mut capture_dates = Vec::new();
    let mut backfill_dates = Vec::new();
    let mut first_open = None;
    for date in ledger.missing(window_start, today, tz) {
        let (start, end) = day_bounds(date, tz);
        if end.timestamp() + LEDGER_GRACE_SECONDS > now.timestamp() {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else if start < memory_since {
            backfill_dates.push(date);
        } else if !memory_whole || running_turns.iter().any(|started| *started < end) {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else {
            capture_dates.push(date);
        }
    }
    LedgerSyncPlan {
        memory_forget: match first_open {
            Some(date) => day_bounds(date, tz).0.min(memory_floor),
            None => memory_floor,
        },
        ledger_prune_before: add_days(today, -LEDGER_RETENTION_DAYS),
        capture_dates,
        backfill_dates,
    }
}

pub const LEDGER_GRACE_SECONDS: i64 = 30 * 60;

pub const LEDGER_MONTH_DAYS: i64 = 30;

const LEDGER_RETENTION_DAYS: i64 = 35;
