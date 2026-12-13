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

pub struct BucketScope<'a, Tz> {
    pub sessions: Vec<&'a Session>,
    pub ledger: &'a Ledger,
    pub prices: &'a PriceTable,
    pub memory: Memory,
    pub now: DateTime<Utc>,
    pub tz: &'a Tz,
}

pub fn usage_buckets<Tz: TimeZone>(scope: &BucketScope<'_, Tz>, period: UsagePeriod) -> Buckets {
    match period {
        UsagePeriod::Hours24 => hour_buckets(scope),
        UsagePeriod::Days7 => day_buckets(scope, Period::Days7),
        UsagePeriod::Days30 => day_buckets(scope, Period::Days30),
    }
}

fn day_buckets<Tz: TimeZone>(scope: &BucketScope<'_, Tz>, period: Period) -> Buckets {
    let today = scope.now.with_timezone(scope.tz).date_naive();
    let first = period
        .window(scope.now, scope.tz)
        .start
        .with_timezone(scope.tz)
        .date_naive();
    let days = (today - first).num_days() + 1;
    (0..days)
        .map(|offset| {
            let date = add_days(first, offset);
            let (start, _) = day_bounds(date, scope.tz);
            (
                start,
                day_rows(
                    &scope.sessions,
                    scope.ledger,
                    scope.prices,
                    scope.memory,
                    date,
                    today,
                    scope.tz,
                ),
            )
        })
        .collect()
}

fn hour_buckets<Tz: TimeZone>(scope: &BucketScope<'_, Tz>) -> Buckets {
    let current = local_hour_floor(scope.now, scope.tz);
    (0..HOURS)
        .rev()
        .map(|back| {
            let label = current - TimeDelta::hours(back);
            let start = hour_start(scope.tz, label);
            let end = if back == 0 {
                scope.now
            } else {
                hour_start(scope.tz, label + TimeDelta::hours(1))
            };
            let known = back == 0 || (scope.memory.whole && start >= scope.memory.since);
            let rows = known.then(|| {
                summarize_day(scope.sessions.iter().copied(), scope.prices, start, end).rows
            });
            (start, rows)
        })
        .collect()
}
