use std::time::{Duration, Instant};

use magic_island_island::usage::UsagePeriod;

use crate::data::DataSource;
use crate::data::tests::{
    TempRoot, expect_no_report, far_day, month_backfill_source, spawn_usage_loop,
};
use chrono::Utc;
use magic_island_protocol::DataEvent;

const WAIT: Duration = Duration::from_secs(5);
const RETRY_AN_HOUR_AWAY: Duration = Duration::from_secs(3600);

fn paused_backfill() -> (TempRoot, DataSource<Utc>) {
    let (root, mut source) = month_backfill_source("urgency-resume", far_day());
    source.backfill_retry = Some(Instant::now() + RETRY_AN_HOUR_AWAY);
    (root, source)
}

#[test]
fn a_paused_backfill_starts_at_once_when_urgency_is_raised() {
    let (_root, source) = paused_backfill();
    let urgency = source.backfill_urgency();
    let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
    urgency.set(true);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let completed =
        std::iter::from_fn(|| reports_rx.recv_timeout(WAIT).ok()).any(|report| report.complete);
    assert!(completed, "the resumed backfill never completed the period");
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_paused_backfill_stays_paused_while_urgency_is_off() {
    let (_root, source) = paused_backfill();
    let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    reports_rx
        .recv_timeout(WAIT)
        .expect("the first report arrives");
    expect_no_report(&reports_rx, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}
