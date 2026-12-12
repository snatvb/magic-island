use std::borrow::Cow;

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};

use magic_island_core::ledger::Ledger;
use magic_island_core::ledger::Memory;
use magic_island_core::ledger::needs_backfill;
use magic_island_core::period::LEDGER_MONTH_DAYS;

use super::*;

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn with_ledger(self, config: LedgerConfig) -> DataSource<Tz> {
        DataSource {
            ledger: Some(config.ledger),
            ledger_path: config.path,
            memory_since: Some(config.memory_since),
            ..self
        }
    }

    pub fn with_provisional_ledger(self, provisional: Ledger) -> DataSource<Tz> {
        let mut source = DataSource {
            provisional: Some(provisional),
            ..self
        };
        source.settle_provisional();
        source
    }

    pub(super) fn month_dates(&self, now: DateTime<Utc>) -> (NaiveDate, NaiveDate) {
        let today = now.with_timezone(&self.tz).date_naive();
        let first = today - TimeDelta::days(LEDGER_MONTH_DAYS - 1);
        (first, today)
    }

    pub(super) fn provisional_dates(
        &self,
        ledger: &Ledger,
        memory: Memory,
        now: DateTime<Utc>,
    ) -> Vec<NaiveDate> {
        let Some(provisional) = self.provisional.as_ref() else {
            return Vec::new();
        };
        let (first, today) = self.month_dates(now);
        ledger
            .missing(first, today, &self.tz)
            .into_iter()
            .filter(|date| provisional.contains_day(*date, &self.tz))
            .filter(|date| !memory.whole || needs_backfill(*date, memory.since, &self.tz))
            .collect()
    }

    pub(super) fn with_provisional_days<'a>(
        &self,
        ledger: &'a Ledger,
        dates: &[NaiveDate],
    ) -> Cow<'a, Ledger> {
        let Some(provisional) = self.provisional.as_ref().filter(|_| !dates.is_empty()) else {
            return Cow::Borrowed(ledger);
        };
        let mut merged = ledger.clone();
        for date in dates {
            if let Some(day) = provisional.stored_day(*date, &self.tz) {
                merged.insert(*date, day.clone());
            }
        }
        Cow::Owned(merged)
    }
}
