use std::sync::mpsc;
use std::time::{Duration, Instant};

use magic_island_domain::period::UsagePeriod;

use crate::backfill::{BackfillMessage, BackfillOutcome};
use crate::loop_time::ManualTime;
use crate::tests::{
    TempRoot, expect_no_report_for, far_day, month_backfill_source, spawn_usage_loop,
};
use crate::{BACKFILL_POLL, DataSource};
use chrono::Utc;
use magic_island_protocol::DataEvent;

const WAIT: Duration = Duration::from_secs(5);
const RETRY_AN_HOUR_AWAY: Duration = Duration::from_secs(3600);

fn paused_backfill() -> (TempRoot, DataSource<Utc>) {
    let (root, mut source) = month_backfill_source("urgency-resume", far_day());
    source.backfill_retry = Some(Instant::now() + RETRY_AN_HOUR_AWAY);
    (root, source)
}

fn polled_a_backfill(time: &ManualTime) -> bool {
    time.waits().iter().any(|wait| *wait <= BACKFILL_POLL)
}

#[test]
fn a_paused_backfill_starts_at_once_when_urgency_is_raised() {
    let (_root, source) = paused_backfill();
    let urgency = source.backfill_urgency();
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    urgency.set(true);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    time.keep_pace_until(BACKFILL_POLL, || {
        reports_rx.try_iter().any(|report| report.complete)
    });
    assert!(
        polled_a_backfill(&time),
        "the loop never waited on the resumed backfill"
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_held_urgency_does_not_restart_a_backfill_that_stalled_while_urgent() {
    let (_root, mut source) = paused_backfill();
    let urgency = source.backfill_urgency();
    let (tx, _rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    urgency.set(true);
    let now = Instant::now();
    source.resume_urgent_backfill(now);
    assert!(
        source.backfill_running,
        "the raised urgency did not start the paused backfill"
    );
    let generation = source.backfill_generation;
    source.receive_backfill(
        BackfillMessage::Done {
            generation,
            outcome: BackfillOutcome::Stalled,
        },
        now,
    );
    assert!(!source.backfill_running);
    source.resume_urgent_backfill(now);
    assert!(
        !source.backfill_running,
        "a held urgency restarted the stalled backfill"
    );
}

#[test]
fn a_paused_backfill_stays_paused_while_urgency_is_off() {
    let (_root, source) = paused_backfill();
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let first = reports_rx
        .recv_timeout(WAIT)
        .expect("the first report arrives");
    assert!(!first.complete, "the paused month was filled in");
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    assert!(
        !polled_a_backfill(&time),
        "the paused backfill resumed without urgency"
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}
