use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};

use magic_island_domain::agent::ReadWindow;
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::memory_floor;
use magic_island_ledger::LEDGER_GRACE_SECONDS;
use magic_island_ledger::LEDGER_RETENTION_DAYS;
use magic_island_ledger::LedgerSyncPlan;
use magic_island_ledger::ledger_sync_plan;
use magic_island_ledger::{Ledger, LedgerDay, summarize_day};

use super::DataSource;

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

    pub(super) fn memory_whole(&self) -> bool {
        self.scan_whole && self.agents.iter().all(|slot| slot.agent.complete())
    }

    pub(super) fn scan_window(&self) -> ReadWindow {
        let since = self.memory_window_start();
        ReadWindow {
            since,
            keep_from: self.memory_since.unwrap_or(since),
        }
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
        self.backfill_generation += 1;
        if let Some(cancel) = &self.backfill_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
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
        self.agents
            .iter_mut()
            .map(|slot| slot.agent.forget_inactive(before, now))
            .sum()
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
        for slot in &mut self.agents {
            slot.agent.retry_failed();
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
        let absent = self.providers_absent(true);
        let mut days = Vec::new();
        for date in dates {
            if ledger.contains_day(*date, &self.tz) {
                continue;
            }
            let (start, end) = day_bounds(*date, &self.tz);
            let mut day = summarize_day(self.sessions(), &self.prices, start, end);
            day.absent = absent.clone();
            days.push((*date, day));
        }
        days
    }

    pub fn remember_ledger_days(&mut self, days: Vec<(NaiveDate, LedgerDay)>) -> bool {
        if self.ledger.is_none() {
            return false;
        }
        let prune = self.retention_date();
        let present = self.providers_absent(false);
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
                if day.absent.iter().any(|provider| present.contains(provider)) {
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

    fn retention_date(&self) -> NaiveDate {
        let now = (self.clock)();
        let today = now.with_timezone(&self.tz).date_naive();
        today
            .checked_sub_days(chrono::Days::new(LEDGER_RETENTION_DAYS.unsigned_abs()))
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
        if let Err(error) = magic_island_store::write_atomically(&path, &ledger.to_json())
            && !self.ledger_warned
        {
            log_line!("ledger: {error}");
            self.ledger_warned = true;
        }
    }
}

#[cfg(test)]
mod tests;
