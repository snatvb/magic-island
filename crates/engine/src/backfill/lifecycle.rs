use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use chrono::{NaiveDate, TimeZone};

use magic_island_domain::agent::Agent;
use magic_island_domain::period::memory_floor;
use magic_island_ledger::ledger_sync_plan;

use super::{
    BackfillControl, BackfillJob, BackfillMessage, BackfillOutcome, HistorySource, job_for_dates,
    run_backfill,
};
use crate::DataSource;
use magic_island_protocol::BackfillUrgency;

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn receive_backfill(&mut self, message: BackfillMessage, now: Instant) -> bool {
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
                self.end_backfill(generation, now);
                false
            }
        }
    }

    pub fn receive_backfill_messages(
        &mut self,
        messages: Vec<BackfillMessage>,
        now: Instant,
    ) -> bool {
        let mut added = false;
        for message in messages {
            added |= self.receive_backfill(message, now);
        }
        added
    }

    fn end_backfill(&mut self, generation: u64, now: Instant) {
        self.backfill_running = false;
        self.backfill_join = None;
        self.backfill_cancel = None;
        self.backfill_retry =
            (generation == self.backfill_generation).then(|| now + LEDGER_BACKFILL_RETRY);
    }

    fn backfill_job(&self, dates: &[NaiveDate]) -> BackfillJob<Tz> {
        let mut sources = Vec::with_capacity(self.agents.len());
        let mut covered: Vec<&dyn Agent> = Vec::new();
        for slot in &self.agents {
            let cover = slot.agent.history_cover();
            if cover.is_some() {
                covered.push(slot.agent.as_ref());
            }
            sources.push(HistorySource {
                spec: Arc::clone(&slot.spec),
                cover,
            });
        }
        let mut job = job_for_dates(
            sources,
            dates,
            self.prices.clone(),
            self.tz.clone(),
            self.backfill_generation,
        );
        for (_, totals) in &mut job.days {
            for agent in &covered {
                totals.add(agent.sessions(), &self.prices);
            }
        }
        job
    }

    pub fn backfill_urgency(&self) -> BackfillUrgency {
        self.backfill_urgency.clone()
    }

    fn waiting_to_retry(&self, now: Instant) -> bool {
        self.backfill_retry.is_some_and(|at| now < at)
    }

    pub fn resume_urgent_backfill(&mut self, now: Instant)
    where
        Tz: Send + 'static,
        Tz::Offset: Send,
    {
        let urgent = self.backfill_urgency.urgent();
        let raised = urgent && !self.backfill_urgent_seen;
        self.backfill_urgent_seen = urgent;
        if raised && !self.backfill_running && self.waiting_to_retry(now) {
            self.backfill_retry = None;
            self.start_ledger_backfill(now);
        }
    }

    pub fn start_ledger_backfill(&mut self, now: Instant)
    where
        Tz: Send + 'static,
        Tz::Offset: Send,
    {
        if self.backfill_running || self.waiting_to_retry(now) {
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
        let clock_now = (self.clock)();
        let floor = memory_floor(clock_now, &self.tz);
        let running_turns = self.running_turns(clock_now);
        let plan = ledger_sync_plan(
            clock_now,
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
        let job = self.backfill_job(&plan.backfill_dates);
        let cancel = Arc::new(AtomicBool::new(false));
        self.backfill_running = true;
        self.backfill_cancel = Some(Arc::clone(&cancel));
        let urgency = self.backfill_urgency.clone();
        let join = std::thread::spawn(move || {
            magic_island_platform::run_in_background_mode();
            let mut control = BackfillControl {
                cancel,
                urgency,
                set_urgent: Box::new(set_thread_urgent),
            };
            run_backfill(job, &mut control, &mut |message| {
                let _ = sender.send(message);
            });
        });
        self.backfill_join = Some(join);
    }

    pub fn note_backfill_stopped(&mut self, now: Instant) -> bool {
        let dead = self.backfill_running
            && self
                .backfill_join
                .as_ref()
                .is_none_or(std::thread::JoinHandle::is_finished);
        if !dead {
            return false;
        }
        self.backfill_join = None;
        self.receive_backfill(
            BackfillMessage::Done {
                generation: self.backfill_generation,
                outcome: BackfillOutcome::Stalled,
            },
            now,
        );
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
        let job = self.backfill_job(&plan.backfill_dates);
        let retry = self.backfill_retry;
        let mut control = BackfillControl {
            cancel: Arc::new(AtomicBool::new(false)),
            urgency: BackfillUrgency::default(),
            set_urgent: Box::new(|_| {}),
        };
        run_backfill(job, &mut control, &mut |message| {
            self.receive_backfill(message, Instant::now());
        });
        self.backfill_retry = retry;
    }
}

fn set_thread_urgent(urgent: bool) {
    if urgent {
        magic_island_platform::leave_background_mode();
    } else {
        magic_island_platform::run_in_background_mode();
    }
}

const LEDGER_BACKFILL_RETRY: Duration = Duration::from_secs(3600);
