use super::*;
use crate::tests::{TempRoot, far_day, month_backfill_source, ms, opencode_db_in, opencode_source};
use magic_island_agent_opencode::fixtures::{create_fixture_db, insert_session};

#[test]
fn an_identical_incomplete_usage_report_is_not_delivered_again() {
    let (_root, mut source) = month_backfill_source("redeliver-usage", far_day());
    let mut delivered = Vec::new();
    let mut pending = None;
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(!report.complete);
    deliver_usage(report, &mut pending, &mut |report| delivered.push(report));
    assert!(pending.is_some(), "the incomplete report is not pending");
    redeliver_incomplete_usage(&mut source, &mut pending, &mut |report| {
        delivered.push(report);
    });
    assert_eq!(
        delivered.len(),
        1,
        "an identical incomplete report was delivered again"
    );
}

#[test]
fn an_identical_incomplete_compare_report_is_not_delivered_again() {
    let (_root, mut source) = month_backfill_source("redeliver-compare", far_day());
    let query = CompareQuery {
        period: UsagePeriod::Days30,
        model: None,
        against: Vec::new(),
    };
    let mut delivered = Vec::new();
    let mut pending = None;
    let report = source.compare_report(&query);
    assert!(!report.complete);
    deliver_compare(report, &mut pending, &mut |report| delivered.push(report));
    assert!(pending.is_some(), "the incomplete report is not pending");
    redeliver_incomplete_compare(&mut source, &mut pending, &mut |report| {
        delivered.push(report);
    });
    assert_eq!(
        delivered.len(),
        1,
        "an identical incomplete report was delivered again"
    );
}

#[test]
fn a_running_polled_session_keeps_polling_without_a_running_row() {
    let root = TempRoot::new("polling-running-without-row");
    let db = opencode_db_in(&root);
    let writer = create_fixture_db(&db, false);
    insert_session(
        &writer,
        "s1",
        ms("2026-11-25T10:02:00Z"),
        None,
        ms("2026-11-25T10:02:00Z"),
    );
    let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
    let without_sessions = source.snapshot();
    assert!(without_sessions.rows.is_empty());
    source.cold_scan().expect("the scan succeeds");
    assert!(polling(&without_sessions, &source));
}
