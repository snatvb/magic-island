use std::cmp::Reverse;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_domain::agent::{
    AgentError, AgentSpec, HistoryCover, HistoryRequest, HistoryWalk,
};
use magic_island_domain::period::day_bounds;
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::{DayTotals, LedgerDay};
use magic_island_pricing::PriceTable;
use magic_island_protocol::BackfillUrgency;

mod lifecycle;

#[derive(Debug, Clone, PartialEq)]
pub enum BackfillMessage {
    Day {
        generation: u64,
        date: NaiveDate,
        day: LedgerDay,
    },
    Done {
        generation: u64,
        outcome: BackfillOutcome,
    },
}

impl BackfillMessage {
    pub fn is_done(&self) -> bool {
        matches!(self, BackfillMessage::Done { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackfillOutcome {
    Finished,
    Stalled,
    Cancelled,
}

pub(super) struct HistorySource {
    pub spec: Arc<dyn AgentSpec>,
    pub cover: Option<HistoryCover>,
}

pub(super) struct BackfillJob<Tz: TimeZone> {
    pub sources: Vec<HistorySource>,
    pub days: Vec<(NaiveDate, DayTotals)>,
    pub prices: PriceTable,
    pub tz: Tz,
    pub generation: u64,
}

pub(super) struct BackfillControl {
    pub cancel: Arc<AtomicBool>,
    pub urgency: BackfillUrgency,
    pub set_urgent: Box<dyn FnMut(bool) + Send>,
}

impl BackfillControl {
    fn apply_urgency(&mut self, applied: &mut bool) {
        let urgent = self.urgency.urgent();
        if urgent == *applied {
            return;
        }
        (self.set_urgent)(urgent);
        *applied = urgent;
    }
}

pub(super) fn job_for_dates<Tz: TimeZone>(
    sources: Vec<HistorySource>,
    dates: &[NaiveDate],
    prices: PriceTable,
    tz: Tz,
    generation: u64,
) -> BackfillJob<Tz> {
    let days = dates.iter().map(|date| empty_day(*date, &tz)).collect();
    BackfillJob {
        sources,
        days,
        prices,
        tz,
        generation,
    }
}

fn empty_day<Tz: TimeZone>(date: NaiveDate, tz: &Tz) -> (NaiveDate, DayTotals) {
    let (start, end) = day_bounds(date, tz);
    (date, DayTotals::new(start, end))
}

pub(super) fn run_backfill<Tz: TimeZone>(
    job: BackfillJob<Tz>,
    control: &mut BackfillControl,
    send: &mut dyn FnMut(BackfillMessage),
) {
    let generation = job.generation;
    let Some(since) = oldest_start(&job) else {
        send(BackfillMessage::Done {
            generation,
            outcome: BackfillOutcome::Finished,
        });
        return;
    };
    let outcome = match Backfill::open(job, since) {
        Some(mut backfill) => backfill.drive(control, send),
        None => BackfillOutcome::Stalled,
    };
    send(BackfillMessage::Done {
        generation,
        outcome,
    });
}

fn oldest_start<Tz: TimeZone>(job: &BackfillJob<Tz>) -> Option<DateTime<Utc>> {
    job.days
        .iter()
        .map(|(date, _)| day_bounds(*date, &job.tz).0)
        .min()
}

struct OpenDay {
    date: NaiveDate,
    start: DateTime<Utc>,
    totals: DayTotals,
}

impl OpenDay {
    fn is_ready(&self, front: Option<DateTime<Utc>>) -> bool {
        front.is_none_or(|front| self.start > front)
    }
}

struct Backfill {
    generation: u64,
    prices: PriceTable,
    walks: Vec<Box<dyn HistoryWalk>>,
    days: VecDeque<OpenDay>,
    absent: BTreeSet<Provider>,
}

impl Backfill {
    fn open<Tz: TimeZone>(job: BackfillJob<Tz>, since: DateTime<Utc>) -> Option<Backfill> {
        let (walks, absent) = open_walks(job.sources, since)?;
        let mut days: Vec<OpenDay> = job
            .days
            .into_iter()
            .map(|(date, totals)| OpenDay {
                date,
                start: day_bounds(date, &job.tz).0,
                totals,
            })
            .collect();
        days.sort_by_key(|day| Reverse(day.date));
        Some(Backfill {
            generation: job.generation,
            prices: job.prices,
            walks,
            days: days.into(),
            absent,
        })
    }

    fn drive(
        &mut self,
        control: &mut BackfillControl,
        send: &mut dyn FnMut(BackfillMessage),
    ) -> BackfillOutcome {
        let mut urgent_applied = false;
        loop {
            if control.cancel.load(Ordering::Relaxed) {
                return BackfillOutcome::Cancelled;
            }
            control.apply_urgency(&mut urgent_applied);
            let Some((index, front)) = self.next_walk() else {
                self.close_ready(None, send);
                return BackfillOutcome::Finished;
            };
            self.close_ready(Some(front), send);
            if let Err(error) = self.step_twice(index) {
                log_line!("ledger backfill: {error}");
                return BackfillOutcome::Stalled;
            }
        }
    }

    fn next_walk(&self) -> Option<(usize, DateTime<Utc>)> {
        let mut next: Option<(usize, DateTime<Utc>)> = None;
        for (index, walk) in self.walks.iter().enumerate() {
            let Some(modified) = walk.next_modified() else {
                continue;
            };
            if next.is_none_or(|(_, latest)| modified > latest) {
                next = Some((index, modified));
            }
        }
        next
    }

    fn step_twice(&mut self, index: usize) -> Result<(), AgentError> {
        self.step(index).or_else(|_| self.step(index))
    }

    fn step(&mut self, index: usize) -> Result<(), AgentError> {
        let days = &mut self.days;
        let prices = &self.prices;
        self.walks[index].step(&mut |session| add_session(days, prices, session))
    }

    fn close_ready(&mut self, front: Option<DateTime<Utc>>, send: &mut dyn FnMut(BackfillMessage)) {
        while let Some(day) = self.take_ready(front) {
            send(self.finish_day(day));
        }
    }

    fn take_ready(&mut self, front: Option<DateTime<Utc>>) -> Option<OpenDay> {
        if !self.days.front()?.is_ready(front) {
            return None;
        }
        self.days.pop_front()
    }

    fn finish_day(&self, day: OpenDay) -> BackfillMessage {
        let mut ledger_day = day.totals.finish();
        ledger_day.absent = self.absent.clone();
        BackfillMessage::Day {
            generation: self.generation,
            date: day.date,
            day: ledger_day,
        }
    }
}

fn add_session(days: &mut VecDeque<OpenDay>, prices: &PriceTable, session: &Session) {
    for day in days.iter_mut() {
        day.totals.add(std::iter::once(session), prices);
    }
}

type OpenedWalks = (Vec<Box<dyn HistoryWalk>>, BTreeSet<Provider>);

fn open_walks(sources: Vec<HistorySource>, since: DateTime<Utc>) -> Option<OpenedWalks> {
    let mut walks = Vec::with_capacity(sources.len());
    let mut absent = BTreeSet::new();
    for source in sources {
        let provider = source.spec.provider();
        match source.spec.history(HistoryRequest {
            since,
            cover: source.cover,
        }) {
            Ok(history) => {
                if history.absent {
                    absent.insert(provider);
                }
                walks.push(history.walk);
            }
            Err(error) => {
                log_line!("ledger backfill: {error}");
                return None;
            }
        }
    }
    Some((walks, absent))
}

#[cfg(test)]
pub(super) fn collect_backfill_days<Tz: TimeZone>(
    specs: &[Arc<dyn AgentSpec>],
    prices: &PriceTable,
    tz: &Tz,
    dates: &[NaiveDate],
) -> Vec<(NaiveDate, LedgerDay)> {
    let sources = specs
        .iter()
        .map(|spec| HistorySource {
            spec: Arc::clone(spec),
            cover: None,
        })
        .collect();
    let job = job_for_dates(sources, dates, prices.clone(), tz.clone(), 0);
    let mut control = BackfillControl {
        cancel: Arc::new(AtomicBool::new(false)),
        urgency: BackfillUrgency::default(),
        set_urgent: Box::new(|_| {}),
    };
    let mut days = Vec::new();
    run_backfill(job, &mut control, &mut |message| {
        if let BackfillMessage::Day { date, day, .. } = message {
            days.push((date, day));
        }
    });
    days.sort_by_key(|(date, _)| *date);
    days
}

#[cfg(test)]
pub(super) fn land_backfill_days<Tz: TimeZone>(
    source: &mut crate::DataSource<Tz>,
    days: Vec<(NaiveDate, LedgerDay)>,
) -> bool {
    let generation = source.backfill_generation;
    land_backfill_days_from(source, generation, days)
}

#[cfg(test)]
pub(super) fn land_backfill_days_from<Tz: TimeZone>(
    source: &mut crate::DataSource<Tz>,
    generation: u64,
    days: Vec<(NaiveDate, LedgerDay)>,
) -> bool {
    let mut added = false;
    for (date, day) in days {
        added |= source.receive_backfill(
            BackfillMessage::Day {
                generation,
                date,
                day,
            },
            std::time::Instant::now(),
        );
    }
    source.receive_backfill(
        BackfillMessage::Done {
            generation,
            outcome: BackfillOutcome::Finished,
        },
        std::time::Instant::now(),
    );
    added
}

#[cfg(test)]
pub(super) fn receive_thread_backfill<Tz: TimeZone>(
    source: &mut crate::DataSource<Tz>,
    rx: &std::sync::mpsc::Receiver<BackfillMessage>,
) -> bool {
    let mut added = false;
    loop {
        let message = rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("a backfill");
        let done = message.is_done();
        added |= source.receive_backfill(message, std::time::Instant::now());
        if done {
            return added;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{TempRoot, assistant, claude_specs};
    use magic_island_domain::session::Provider;

    const OPUS: &str = "claude-opus-5-5";
    const DAY_START: &str = "2026-11-30T10:00:00.000Z";

    fn dates() -> [NaiveDate; 2] {
        [
            NaiveDate::from_ymd_opt(2026, 11, 30).expect("valid date"),
            NaiveDate::from_ymd_opt(2026, 12, 1).expect("valid date"),
        ]
    }

    fn backfill(root: &TempRoot) -> Vec<(NaiveDate, LedgerDay)> {
        collect_backfill_days(
            &claude_specs(&root.path),
            &PriceTable::embedded(),
            &Utc,
            &dates(),
        )
    }

    #[test]
    fn a_response_copied_into_a_second_project_folder_is_counted_once() {
        let root = TempRoot::new("backfill-shared-response");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p2/s2.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        let days = backfill(&root);
        assert_eq!(days[0].1.rows.len(), 1);
        assert_eq!(days[0].1.rows[0].tokens.input, 1000);
    }

    #[test]
    fn a_subagent_answer_counts_in_its_session_day() {
        let root = TempRoot::new("backfill-subagent");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p1/s1/subagents/a.jsonl",
            &assistant(DAY_START, "msg_2", OPUS, "end_turn", 2000, 0),
            None,
        );
        let days = backfill(&root);
        assert_eq!(days[0].1.rows.len(), 1);
        assert_eq!(days[0].1.rows[0].tokens.input, 3000);
    }

    #[test]
    fn two_sessions_with_one_model_on_a_day_give_a_row_each() {
        let root = TempRoot::new("backfill-row-each");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p2/s2.jsonl",
            &assistant(DAY_START, "msg_2", OPUS, "end_turn", 2000, 0),
            None,
        );
        let days = backfill(&root);
        let keyed: Vec<(&str, u64)> = days[0]
            .1
            .rows
            .iter()
            .map(|row| (row.session.as_str(), row.tokens.input))
            .collect();
        assert_eq!(keyed, vec![("s1", 1000), ("s2", 2000)]);
        assert_eq!(days[0].1.rows[0].unreported.input, 1000);
    }

    #[test]
    fn the_backfilled_day_lists_each_session_in_its_table() {
        let root = TempRoot::new("backfill-session-table");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p2/s2.jsonl",
            &assistant(DAY_START, "msg_2", OPUS, "end_turn", 2000, 0),
            None,
        );
        let days = backfill(&root);
        let ids: Vec<&str> = days[0]
            .1
            .sessions
            .iter()
            .map(|session| session.id.as_str())
            .collect();
        assert_eq!(ids, vec!["s1", "s2"]);
        assert!(days[1].1.sessions.is_empty());
    }

    #[test]
    fn without_a_claude_logs_folder_every_day_is_claude_absent_and_empty() {
        let root = TempRoot::missing("backfill-no-logs");
        let days = backfill(&root);
        assert_eq!(days.len(), 2);
        for (_, day) in &days {
            assert!(day.is_absent(Provider::Claude));
            assert!(day.rows.is_empty());
        }
    }
}

#[cfg(test)]
mod copies;
#[cfg(test)]
mod driver_tests;
#[cfg(test)]
mod urgency_tests;
