use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};

use magic_island_core::agent::AgentSpec;
use magic_island_core::island::{LEDGER_GRACE_SECONDS, LedgerSyncPlan, ledger_sync_plan};
use magic_island_core::ledger::{Ledger, LedgerDay, day_bounds, summarize_day};
use magic_island_core::period::memory_floor;

use super::DataSource;
use super::backfill::collect_backfill_days;
use crate::opencode_agent::OpenCodeSpec;

impl<Tz: TimeZone> DataSource<Tz> {
    pub(super) fn settle_provisional(&mut self) {
        let (Some(provisional), Some(ledger)) = (self.provisional.as_ref(), self.ledger.as_ref())
        else {
            self.provisional = None;
            return;
        };
        let (first, today) = self.month_dates((self.clock)());
        let mut kept = Ledger::new(BTreeMap::new(), Vec::new());
        for date in ledger.missing(first, today, &self.tz) {
            if let Some(day) = provisional.stored_day(date, &self.tz) {
                kept.insert(date, day.clone());
            }
        }
        self.provisional = (!kept.is_empty()).then_some(kept);
    }

    pub(super) fn note_log_read(&mut self, path: &Path, outcome: io::Result<bool>) {
        match outcome {
            Ok(_) => {
                self.failed_reads.remove(path);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.failed_reads.remove(path);
            }
            Err(_) => {
                self.failed_reads.insert(path.to_path_buf());
            }
        }
    }

    pub(super) fn memory_whole(&self) -> bool {
        self.scan_whole && self.failed_reads.is_empty()
    }

    pub(super) fn memory_window_start(&self) -> DateTime<Utc> {
        let now = (self.clock)();
        memory_floor(now - TimeDelta::seconds(LEDGER_GRACE_SECONDS), &self.tz)
    }

    pub(super) fn recount_ledger(&mut self) {
        let Some(stale) = self.ledger.take() else {
            return;
        };
        self.ledger = Some(stale.emptied_for(self.prices.tiers()));
        let mut provisional = self
            .provisional
            .take()
            .unwrap_or_else(|| Ledger::new(BTreeMap::new(), Vec::new()));
        provisional.absorb(stale);
        self.provisional = Some(provisional);
        self.settle_provisional();
        self.backfill_stale = self.backfill_running;
        self.backfill_retry = None;
    }

    #[cfg(test)]
    pub fn provisional_days(&self) -> usize {
        self.provisional.as_ref().map_or(0, Ledger::len)
    }

    #[cfg(test)]
    pub fn forget_old(&mut self) -> usize {
        let now = (self.clock)();
        let before = memory_floor(now, &self.tz);
        self.forget_before(before, now)
    }

    fn forget_before(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let mut dropped = self.store.forget_inactive(before, now);
        if let Some(part) = self.opencode.as_mut() {
            dropped += part.store.forget_inactive(before, now);
        }
        dropped
    }

    pub fn maintain_ledger(&mut self) -> usize {
        self.retry_failed_reads();
        let now = (self.clock)();
        let plan = self.sync_plan(now);
        let mut changed = false;
        if let Some(plan) = plan.as_ref() {
            changed = self.capture_days(&plan.capture_dates);
        }
        let cutoff = plan
            .as_ref()
            .map_or(memory_floor(now, &self.tz), |plan| plan.memory_forget);
        let dropped = self.forget_before(cutoff, now);
        if let Some(plan) = plan.as_ref() {
            self.prune_ledger(plan.ledger_prune_before);
            if self.memory_since.is_some_and(|since| cutoff > since) {
                self.memory_since = Some(cutoff);
            }
        }
        changed |= dropped > 0;
        if changed {
            self.save_ledger();
        }
        dropped
    }

    fn retry_failed_reads(&mut self) {
        for path in self.failed_reads.clone() {
            let outcome = self.store.ingest(&path);
            self.note_log_read(&path, outcome);
        }
    }

    pub fn capture_ledger_days(&mut self) {
        let now = (self.clock)();
        let Some(plan) = self.sync_plan(now) else {
            return;
        };
        if self.capture_days(&plan.capture_dates) {
            self.save_ledger();
        }
    }

    fn sync_plan(&self, now: DateTime<Utc>) -> Option<LedgerSyncPlan> {
        let ledger = self.ledger.as_ref()?;
        let since = self.memory_since?;
        let running_turns = self.running_turns(now);
        Some(ledger_sync_plan(
            now,
            &self.tz,
            ledger,
            since,
            memory_floor(now, &self.tz),
            &running_turns,
            self.memory_whole(),
        ))
    }

    fn capture_days(&mut self, dates: &[NaiveDate]) -> bool {
        let days = self.summarize_missing(dates);
        if days.is_empty() {
            return false;
        }
        let Some(ledger) = self.ledger.as_mut() else {
            return false;
        };
        for (date, day) in days {
            ledger.insert(date, day);
        }
        self.settle_provisional();
        true
    }

    fn summarize_missing(&self, dates: &[NaiveDate]) -> Vec<(NaiveDate, LedgerDay)> {
        let Some(ledger) = self.ledger.as_ref() else {
            return Vec::new();
        };
        let claude_absent = !self.store.root().is_dir();
        let mut days = Vec::new();
        for date in dates {
            if ledger.contains_day(*date, &self.tz) {
                continue;
            }
            let (start, end) = day_bounds(*date, &self.tz);
            let mut day = summarize_day(self.sessions(), &self.prices, start, end);
            day.claude_absent = claude_absent;
            days.push((*date, day));
        }
        days
    }

    pub fn remember_ledger_days(&mut self, days: Vec<(NaiveDate, LedgerDay)>) -> bool {
        if self.ledger.is_none() {
            return false;
        }
        let prune = self.retention_date();
        let changed = {
            let Some(ledger) = self.ledger.as_mut() else {
                return false;
            };
            let tz = &self.tz;
            let mut changed = false;
            for (date, day) in days {
                if ledger.contains_day(date, tz) {
                    continue;
                }
                if day.claude_absent && self.store.root().is_dir() {
                    continue;
                }
                ledger.insert(date, day);
                changed = true;
            }
            if changed {
                ledger.prune_before(prune);
            }
            changed
        };
        if changed {
            self.settle_provisional();
            self.save_ledger();
        }
        changed
    }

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

    fn retention_date(&self) -> NaiveDate {
        let now = (self.clock)();
        let today = now.with_timezone(&self.tz).date_naive();
        today
            .checked_sub_days(chrono::Days::new(LEDGER_RETENTION_DAYS))
            .expect("the clock stays inside the chrono range")
    }

    fn prune_ledger(&mut self, before: NaiveDate) {
        let removed = {
            let Some(ledger) = self.ledger.as_mut() else {
                return;
            };
            let kept = ledger.len();
            ledger.prune_before(before);
            ledger.len() < kept
        };
        if removed {
            self.save_ledger();
        }
    }

    pub(super) fn save_ledger(&mut self) {
        if self.provisional.is_some() {
            return;
        }
        let (Some(path), Some(ledger)) = (self.ledger_path.clone(), self.ledger.as_ref()) else {
            return;
        };
        if let Err(error) = crate::config::write_atomically(&path, &ledger.to_json())
            && !self.ledger_warned
        {
            log_line!("ledger: {error}");
            self.ledger_warned = true;
        }
    }

    fn history_specs(&self) -> Vec<Arc<dyn AgentSpec>> {
        let claude: Arc<dyn AgentSpec> = Arc::new(magic_island_core::claude::ClaudeSpec::new(
            self.store.root().to_path_buf(),
            self.store.filters().to_vec(),
        ));
        let mut specs = vec![claude];
        if let Some(part) = self.opencode.as_ref() {
            let opencode: Arc<dyn AgentSpec> = Arc::new(OpenCodeSpec::new(part.db.clone()));
            specs.push(opencode);
        }
        specs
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

const LEDGER_RETENTION_DAYS: u64 = 35;
const LEDGER_BACKFILL_RETRY: Duration = Duration::from_secs(3600);

#[cfg(test)]
mod tests;
