use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{NaiveDate, TimeZone};

use magic_island_core::agent::AgentSpec;
use magic_island_core::island::ledger_sync_plan;
use magic_island_core::ledger::{LedgerDay, day_bounds};
use magic_island_core::period::memory_floor;

use super::collect_backfill_days;
use crate::data::DataSource;

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn finish_ledger_backfill(&mut self, days: Vec<(NaiveDate, LedgerDay)>) -> bool {
        self.backfill_running = false;
        self.backfill_join = None;
        if std::mem::take(&mut self.backfill_stale) {
            self.backfill_retry = None;
            return false;
        }
        self.backfill_retry = Some(Instant::now() + LEDGER_BACKFILL_RETRY);
        self.remember_ledger_days(days)
    }

    fn history_specs(&self) -> Vec<Arc<dyn AgentSpec>> {
        self.agents
            .iter()
            .map(|slot| Arc::clone(&slot.spec))
            .collect()
    }

    pub fn start_ledger_backfill(&mut self)
    where
        Tz: Send + 'static,
        Tz::Offset: Send,
    {
        if self.backfill_running || self.backfill_retry.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let Some(sender) = self.backfill_tx.clone() else {
            return;
        };
        let Some(ledger) = self.ledger.as_ref() else {
            return;
        };
        let Some(memory_since) = self.memory_since else {
            return;
        };
        let now = (self.clock)();
        let floor = memory_floor(now, &self.tz);
        let running_turns = self.running_turns(now);
        let plan = ledger_sync_plan(
            now,
            &self.tz,
            ledger,
            memory_since,
            floor,
            &running_turns,
            self.memory_whole(),
        );
        if plan.backfill_dates.is_empty() {
            self.backfill_retry = None;
            return;
        }
        let dates = plan.backfill_dates;
        let since = day_bounds(dates[0], &self.tz).0;
        let specs = self.history_specs();
        let prices = self.prices.clone();
        let tz = self.tz.clone();
        self.backfill_running = true;
        let join = std::thread::spawn(move || {
            crate::platform::run_in_background_mode();
            let days = collect_backfill_days(&specs, &prices, &tz, since, &dates);
            let _ = sender.send(days);
        });
        self.backfill_join = Some(join);
    }

    pub fn note_backfill_stopped(&mut self) -> bool {
        let dead = self.backfill_running
            && self
                .backfill_join
                .as_ref()
                .is_none_or(std::thread::JoinHandle::is_finished);
        if !dead {
            return false;
        }
        self.backfill_join = None;
        self.finish_ledger_backfill(Vec::new());
        true
    }

    pub fn run_ledger_backfill_sync(&mut self) {
        let (Some(ledger), Some(memory_since)) = (self.ledger.as_ref(), self.memory_since) else {
            return;
        };
        let now = (self.clock)();
        let floor = memory_floor(now, &self.tz);
        let running_turns = self.running_turns(now);
        let plan = ledger_sync_plan(
            now,
            &self.tz,
            ledger,
            memory_since,
            floor,
            &running_turns,
            self.memory_whole(),
        );
        if plan.backfill_dates.is_empty() {
            return;
        }
        let dates = plan.backfill_dates;
        let since = day_bounds(dates[0], &self.tz).0;
        let specs = self.history_specs();
        let prices = self.prices.clone();
        let tz = self.tz.clone();
        let days = collect_backfill_days(&specs, &prices, &tz, since, &dates);
        self.remember_ledger_days(days);
    }
}

const LEDGER_BACKFILL_RETRY: Duration = Duration::from_secs(3600);
