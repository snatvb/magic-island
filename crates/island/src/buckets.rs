use chrono::{DateTime, TimeDelta, TimeZone, Utc};

use crate::day_rows;
use magic_island_domain::period::add_days;
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::{Period, UsagePeriod, hour_start, local_hour_floor};
use magic_island_domain::session::Session;
use magic_island_ledger::Memory;
use magic_island_ledger::{Ledger, LedgerRow, summarize_day};
use magic_island_pricing::PriceTable;

const HOURS: i64 = 24;

pub type Buckets = Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)>;

pub fn usage_buckets<Tz: TimeZone>(
    period: UsagePeriod,
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Buckets {
    match period {
        UsagePeriod::Hours24 => hour_buckets(sessions, prices, memory, now, tz),
        UsagePeriod::Days7 => day_buckets(sessions, ledger, prices, memory, Period::Days7, now, tz),
        UsagePeriod::Days30 => {
            day_buckets(sessions, ledger, prices, memory, Period::Days30, now, tz)
        }
    }
}

fn day_buckets<Tz: TimeZone>(
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    period: Period,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Buckets {
    let today = now.with_timezone(tz).date_naive();
    let first = period.window(now, tz).start.with_timezone(tz).date_naive();
    let days = (today - first).num_days() + 1;
    (0..days)
        .map(|offset| {
            let date = add_days(first, offset);
            let (start, _) = day_bounds(date, tz);
            (
                start,
                day_rows(sessions, ledger, prices, memory, date, today, tz),
            )
        })
        .collect()
}

fn hour_buckets<Tz: TimeZone>(
    sessions: &[&Session],
    prices: &PriceTable,
    memory: Memory,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Buckets {
    let current = local_hour_floor(now, tz);
    (0..HOURS)
        .rev()
        .map(|back| {
            let label = current - TimeDelta::hours(back);
            let start = hour_start(tz, label);
            let end = if back == 0 {
                now
            } else {
                hour_start(tz, label + TimeDelta::hours(1))
            };
            let known = back == 0 || (memory.whole && start >= memory.since);
            let rows =
                known.then(|| summarize_day(sessions.iter().copied(), prices, start, end).rows);
            (start, rows)
        })
        .collect()
}
