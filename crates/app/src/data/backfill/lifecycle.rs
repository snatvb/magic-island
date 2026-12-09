use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use chrono::TimeZone;

use magic_island_core::island::ledger_sync_plan;
use magic_island_core::period::memory_floor;

use super::{
    BackfillControl, BackfillMessage, BackfillOutcome, HistorySource, job_for_dates, run_backfill,
};
use crate::data::DataSource;

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn receive_backfill(&mut self, message: BackfillMessage) -> bool {
        match message {
            BackfillMessage::Day {
                generation,
                date,
                day,
            } => {
                generation == self.backfill_generation
                    && self.remember_ledger_days(vec![(date, day)])
            }
            BackfillMessage::Done { generation, .. } => {
                self.end_backfill(generation);
                false
            }
        }
    }

    pub fn receive_backfill_messages(&mut self, messages: Vec<BackfillMessage>) -> bool {
        let mut added = false;
        for message in messages {
            added |= self.receive_backfill(message);
        }
        added
    }

    fn end_backfill(&mut self, generation: u64) {
        self.backfill_running = false;
        self.backfill_join = None;
        self.backfill_cancel = None;
        self.backfill_retry = (generation == self.backfill_generation)
            .then(|| Instant::now() + LEDGER_BACKFILL_RETRY);
    }

    fn history_sources(&self) -> Vec<HistorySource> {
        self.agents
            .iter()
            .map(|slot| HistorySource {
                spec: Arc::clone(&slot.spec),
                cover: None,
            })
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
        let job = job_for_dates(
            self.history_sources(),
            &plan.backfill_dates,
            self.prices.clone(),
            self.tz.clone(),
            self.backfill_generation,
        );
        let cancel = Arc::new(AtomicBool::new(false));
        self.backfill_running = true;
        self.backfill_cancel = Some(Arc::clone(&cancel));
        let join = std::thread::spawn(move || {
            crate::platform::run_in_background_mode();
            let mut control = BackfillControl { cancel };
            run_backfill(job, &mut control, &mut |message| {
                let _ = sender.send(message);
            });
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
        self.receive_backfill(BackfillMessage::Done {
            generation: self.backfill_generation,
            outcome: BackfillOutcome::Stalled,
        });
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
        let job = job_for_dates(
            self.history_sources(),
            &plan.backfill_dates,
            self.prices.clone(),
            self.tz.clone(),
            self.backfill_generation,
        );
        let retry = self.backfill_retry;
        let mut control = BackfillControl {
            cancel: Arc::new(AtomicBool::new(false)),
        };
        run_backfill(job, &mut control, &mut |message| {
            self.receive_backfill(message);
        });
        self.backfill_retry = retry;
    }
}

const LEDGER_BACKFILL_RETRY: Duration = Duration::from_secs(3600);
