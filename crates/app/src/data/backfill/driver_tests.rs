use super::*;
use crate::data::tests::utc;
use std::collections::VecDeque;
use std::sync::Mutex;

use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, History, HistoryRequest, HistoryWalk,
};
use magic_island_domain::session::Session;

type Log = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
struct UnitPlan {
    name: &'static str,
    modified: DateTime<Utc>,
    failures: usize,
}

fn unit(name: &'static str, modified: &str, failures: usize) -> UnitPlan {
    UnitPlan {
        name,
        modified: utc(modified),
        failures,
    }
}

struct FakeWalk {
    units: VecDeque<UnitPlan>,
    log: Log,
}

impl HistoryWalk for FakeWalk {
    fn next_modified(&self) -> Option<DateTime<Utc>> {
        self.units.front().map(|unit| unit.modified)
    }

    fn step(&mut self, _visit: &mut dyn FnMut(&Session)) -> Result<(), AgentError> {
        let Some(unit) = self.units.front_mut() else {
            return Ok(());
        };
        if unit.failures > 0 {
            unit.failures -= 1;
            push(&self.log, format!("fail {}", unit.name));
            return Err(AgentError::new("unreadable unit"));
        }
        push(&self.log, format!("step {}", unit.name));
        self.units.pop_front();
        Ok(())
    }
}

struct FakeSpec {
    units: Vec<UnitPlan>,
    open_error: bool,
    log: Log,
}

impl AgentSpec for FakeSpec {
    fn provider(&self) -> Provider {
        Provider::Claude
    }

    fn history(&self, _request: HistoryRequest) -> Result<History, AgentError> {
        if self.open_error {
            return Err(AgentError::new("history unavailable"));
        }
        Ok(History {
            absent: false,
            walk: Box::new(FakeWalk {
                units: self.units.clone().into(),
                log: Arc::clone(&self.log),
            }),
        })
    }

    fn open(&self) -> Box<dyn Agent> {
        panic!("the backfill driver never opens an agent")
    }
}

fn fake(units: Vec<UnitPlan>, log: &Log) -> FakeSpec {
    FakeSpec {
        units,
        open_error: false,
        log: Arc::clone(log),
    }
}

fn push(log: &Log, entry: String) {
    log.lock().expect("the log lock").push(entry);
}

fn entries(log: &Log) -> Vec<String> {
    log.lock().expect("the log lock").clone()
}

fn new_log() -> Log {
    Arc::new(Mutex::new(Vec::new()))
}

fn dates() -> Vec<NaiveDate> {
    ["2026-12-01", "2026-12-02", "2026-12-03"]
        .iter()
        .map(|day| utc(&format!("{day}T00:00:00Z")).date_naive())
        .collect()
}

fn describe(message: &BackfillMessage) -> String {
    match message {
        BackfillMessage::Day { date, .. } => format!("day {date}"),
        BackfillMessage::Done { outcome, .. } => format!("done {outcome:?}"),
    }
}

fn run_fakes(
    specs: Vec<FakeSpec>,
    log: &Log,
    cancel: &Arc<AtomicBool>,
    mut on_message: impl FnMut(&BackfillMessage),
) -> Vec<BackfillMessage> {
    let sources = specs
        .into_iter()
        .map(|spec| HistorySource {
            spec: Arc::new(spec),
            cover: None,
        })
        .collect();
    let job = job_for_dates(sources, &dates(), PriceTable::embedded(), Utc, 0);
    let mut control = BackfillControl {
        cancel: Arc::clone(cancel),
        urgency: BackfillUrgency::default(),
        set_urgent: Box::new(|_| {}),
    };
    let mut sent = Vec::new();
    run_backfill(job, &mut control, &mut |message| {
        on_message(&message);
        push(log, describe(&message));
        sent.push(message);
    });
    sent
}

fn quiet_run(specs: Vec<FakeSpec>, log: &Log) -> Vec<BackfillMessage> {
    run_fakes(specs, log, &Arc::new(AtomicBool::new(false)), |_| {})
}

fn run_with_urgency(
    specs: Vec<FakeSpec>,
    log: &Log,
    urgency: &BackfillUrgency,
    mut on_message: impl FnMut(&BackfillMessage),
) {
    let sources = specs
        .into_iter()
        .map(|spec| HistorySource {
            spec: Arc::new(spec),
            cover: None,
        })
        .collect();
    let job = job_for_dates(sources, &dates(), PriceTable::embedded(), Utc, 0);
    let recorder = Arc::clone(log);
    let mut control = BackfillControl {
        cancel: Arc::new(AtomicBool::new(false)),
        urgency: urgency.clone(),
        set_urgent: Box::new(move |urgent| push(&recorder, format!("urgent {urgent}"))),
    };
    run_backfill(job, &mut control, &mut |message| {
        on_message(&message);
        push(log, describe(&message));
    });
}

fn three_day_walk(log: &Log) -> FakeSpec {
    fake(
        vec![
            unit("a1", "2026-12-03T10:00:00Z", 0),
            unit("a2", "2026-12-02T10:00:00Z", 0),
            unit("a3", "2026-12-01T10:00:00Z", 0),
        ],
        log,
    )
}

#[test]
fn the_priority_follows_urgency_when_it_changes_between_steps() {
    let log = new_log();
    let urgency = BackfillUrgency::default();
    let raise_then_lower = urgency.clone();
    run_with_urgency(
        vec![three_day_walk(&log)],
        &log,
        &urgency,
        |message| match message {
            BackfillMessage::Day { date, .. } if *date == dates()[2] => {
                raise_then_lower.set(true);
            }
            BackfillMessage::Day { date, .. } if *date == dates()[1] => {
                raise_then_lower.set(false);
            }
            _ => {}
        },
    );
    assert_eq!(
        entries(&log),
        [
            "step a1",
            "day 2026-12-03",
            "step a2",
            "urgent true",
            "day 2026-12-02",
            "step a3",
            "urgent false",
            "day 2026-12-01",
            "done Finished",
        ]
    );
}

#[test]
fn the_priority_is_not_touched_while_urgency_stays_off() {
    let log = new_log();
    run_with_urgency(
        vec![three_day_walk(&log)],
        &log,
        &BackfillUrgency::default(),
        |_| {},
    );
    assert_eq!(
        entries(&log),
        [
            "step a1",
            "day 2026-12-03",
            "step a2",
            "day 2026-12-02",
            "step a3",
            "day 2026-12-01",
            "done Finished",
        ]
    );
}

#[test]
fn days_are_sent_newest_first_as_soon_as_the_walks_pass_them() {
    let log = new_log();
    let a = fake(
        vec![
            unit("a1", "2026-12-03T10:00:00Z", 0),
            unit("a2", "2026-12-01T08:00:00Z", 0),
        ],
        &log,
    );
    let b = fake(vec![unit("b1", "2026-12-02T09:00:00Z", 0)], &log);
    quiet_run(vec![b, a], &log);
    assert_eq!(
        entries(&log),
        [
            "step a1",
            "day 2026-12-03",
            "step b1",
            "day 2026-12-02",
            "step a2",
            "day 2026-12-01",
            "done Finished",
        ]
    );
}

#[test]
fn a_unit_exactly_at_a_day_start_keeps_that_day_open_until_it_is_stepped() {
    let log = new_log();
    let a = fake(
        vec![
            unit("a1", "2026-12-03T10:00:00Z", 0),
            unit("a2", "2026-12-02T00:00:00Z", 0),
            unit("a3", "2026-12-01T10:00:00Z", 0),
        ],
        &log,
    );
    quiet_run(vec![a], &log);
    assert_eq!(
        entries(&log),
        [
            "step a1",
            "day 2026-12-03",
            "step a2",
            "day 2026-12-02",
            "step a3",
            "day 2026-12-01",
            "done Finished",
        ]
    );
}

#[test]
fn a_unit_at_the_latest_instant_is_stepped_before_any_day_closes() {
    let log = new_log();
    let far = fake(
        vec![UnitPlan {
            name: "far",
            modified: DateTime::<Utc>::MAX_UTC,
            failures: 0,
        }],
        &log,
    );
    let near = fake(vec![unit("b1", "2026-12-02T12:00:00Z", 0)], &log);
    quiet_run(vec![near, far], &log);
    assert_eq!(
        entries(&log),
        [
            "step far",
            "day 2026-12-03",
            "step b1",
            "day 2026-12-02",
            "day 2026-12-01",
            "done Finished",
        ]
    );
}

#[test]
fn a_cancel_during_the_walk_stops_before_days_an_unread_unit_could_touch() {
    let log = new_log();
    let a = fake(
        vec![
            unit("a1", "2026-12-03T10:00:00Z", 0),
            unit("a2", "2026-12-02T10:00:00Z", 0),
            unit("a3", "2026-12-01T10:00:00Z", 0),
        ],
        &log,
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let sent = run_fakes(vec![a], &log, &cancel, |message| {
        if matches!(message, BackfillMessage::Day { .. }) {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(
        entries(&log),
        ["step a1", "day 2026-12-03", "step a2", "done Cancelled"]
    );
    assert_eq!(
        sent.last(),
        Some(&BackfillMessage::Done {
            generation: 0,
            outcome: BackfillOutcome::Cancelled,
        })
    );
}

#[test]
fn one_failed_step_is_retried_at_once_and_the_backfill_finishes() {
    let log = new_log();
    let a = fake(
        vec![
            unit("a1", "2026-12-03T10:00:00Z", 1),
            unit("a2", "2026-12-01T08:00:00Z", 0),
        ],
        &log,
    );
    quiet_run(vec![a], &log);
    assert_eq!(
        entries(&log),
        [
            "fail a1",
            "step a1",
            "day 2026-12-03",
            "day 2026-12-02",
            "step a2",
            "day 2026-12-01",
            "done Finished",
        ]
    );
}

#[test]
fn two_failed_steps_stall_and_hold_back_the_days_at_or_before_the_stuck_unit() {
    let log = new_log();
    let a = fake(
        vec![
            unit("a0", "2026-12-03T10:00:00Z", 0),
            unit("a1", "2026-12-02T10:00:00Z", 2),
            unit("a2", "2026-12-01T10:00:00Z", 0),
        ],
        &log,
    );
    let sent = quiet_run(vec![a], &log);
    assert_eq!(
        entries(&log),
        [
            "step a0",
            "day 2026-12-03",
            "fail a1",
            "fail a1",
            "done Stalled",
        ]
    );
    assert_eq!(sent.len(), 2);
}

#[test]
fn a_history_that_cannot_open_stalls_without_days() {
    let log = new_log();
    let broken = FakeSpec {
        units: vec![unit("a1", "2026-12-03T10:00:00Z", 0)],
        open_error: true,
        log: Arc::clone(&log),
    };
    let sent = quiet_run(vec![broken], &log);
    assert_eq!(entries(&log), ["done Stalled"]);
    assert_eq!(
        sent,
        vec![BackfillMessage::Done {
            generation: 0,
            outcome: BackfillOutcome::Stalled,
        }]
    );
}
