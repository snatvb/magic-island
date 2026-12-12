use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use crate::needs_backfill;
use magic_island_domain::period::PeriodWindow;
use magic_island_domain::period::add_days;

use super::{Ledger, day_bounds};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LedgerProgress {
    pub needed: usize,
    pub stored: usize,
    pub pending: Vec<NaiveDate>,
    pub recounting: bool,
    pub loading: bool,
}

pub struct LedgerFacts<'a> {
    pub ledger: &'a Ledger,
    pub provisional: &'a [NaiveDate],
    pub memory_since: DateTime<Utc>,
    pub loading: bool,
}

pub fn ledger_progress<Tz: TimeZone>(
    facts: LedgerFacts<'_>,
    window: PeriodWindow,
    tz: &Tz,
) -> LedgerProgress {
    let needed: Vec<NaiveDate> = window_days(window, tz)
        .into_iter()
        .filter(|date| needs_backfill(*date, facts.memory_since, tz))
        .collect();
    let pending: Vec<NaiveDate> = needed
        .iter()
        .copied()
        .filter(|date| !facts.ledger.contains_day(*date, tz))
        .collect();
    let loading = facts.loading && !pending.is_empty();
    LedgerProgress {
        needed: needed.len(),
        stored: needed.len() - pending.len(),
        pending,
        recounting: recounts(facts.provisional, window, tz),
        loading,
    }
}

fn window_days<Tz: TimeZone>(window: PeriodWindow, tz: &Tz) -> Vec<NaiveDate> {
    let mut days = Vec::new();
    let mut date = window.start.with_timezone(tz).date_naive();
    loop {
        let (start, _) = day_bounds(date, tz);
        if start >= window.end {
            return days;
        }
        if start >= window.start {
            days.push(date);
        }
        date = add_days(date, 1);
    }
}

fn recounts<Tz: TimeZone>(provisional: &[NaiveDate], window: PeriodWindow, tz: &Tz) -> bool {
    provisional
        .iter()
        .any(|date| day_bounds(*date, tz).0 >= window.start)
}

#[cfg(test)]
mod tests;
