use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use super::Ledger;
use magic_island_domain::period::{LEDGER_MONTH_DAYS, add_days, day_bounds};

#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub since: DateTime<Utc>,
    pub whole: bool,
}

impl Memory {
    pub fn empty() -> Memory {
        Memory {
            since: DateTime::<Utc>::MIN_UTC,
            whole: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerSyncPlan {
    pub memory_forget: DateTime<Utc>,
    pub ledger_prune_before: NaiveDate,
    pub capture_dates: Vec<NaiveDate>,
    pub backfill_dates: Vec<NaiveDate>,
}

pub fn needs_backfill<Tz: TimeZone>(date: NaiveDate, memory_since: DateTime<Utc>, tz: &Tz) -> bool {
    day_bounds(date, tz).0 < memory_since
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
        let (_, end) = day_bounds(date, tz);
        if end.timestamp() + LEDGER_GRACE_SECONDS > now.timestamp() {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else if needs_backfill(date, memory_since, tz) {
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

pub const LEDGER_RETENTION_DAYS: i64 = 35;
