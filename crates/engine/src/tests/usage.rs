use super::*;
use crate::tests::reports::next_complete_report;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::period::memory_floor;
use std::sync::Arc;
use std::thread;

#[test]
fn a_usage_request_answers_with_a_report_for_that_period() {
    let (root, clock) = usage_fixture_root("usage-period");
    let (events, receiver) = mpsc::channel();
    events
        .send(changed(vec![root.path.join("p/a.jsonl")]))
        .unwrap();
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Hours24))
        .unwrap();
    let (reports, reports_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            root.source(clock),
            receiver,
            loop_time,
            loop_timings(20, 10_000),
            outputs(
                |_| {},
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
                |_| {},
            ),
        )
    });
    time.run_for(Duration::from_millis(20));

    let report = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("a report arrives");
    assert_eq!(report.period, UsagePeriod::Hours24);
    assert_eq!(report.points.len(), 24);
    assert!(
        report.usd > 0.0,
        "the current hour is priced: {}",
        report.usd
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_period_switch_while_one_is_in_flight_delivers_only_the_latest() {
    let (root, clock) = usage_fixture_root("usage-latest");
    let (events, receiver) = mpsc::channel();
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days7))
        .unwrap();
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let (reports, reports_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            root.source(clock),
            receiver,
            loop_time,
            loop_timings(20, 10_000),
            outputs(
                |_| {},
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
                |_| {},
            ),
        )
    });
    time.run_for(Duration::from_millis(20));

    let report = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("a report arrives");
    assert_eq!(report.period, UsagePeriod::Days30);
    assert_eq!(report.points.len(), 30);
    time.run_for(Duration::from_millis(500));
    assert!(
        reports_rx.try_recv().is_err(),
        "only the latest period must be answered"
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_incomplete_usage_report_is_recomputed_when_the_backfill_lands() {
    let (_root, source) = month_backfill_source("usage-backfill-follow", far_day());
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first report arrives");
    assert_eq!(first.period, UsagePeriod::Days30);
    assert!(!first.complete, "2026-11-22 is not in the ledger yet");
    let unknown = first
        .points
        .iter()
        .filter(|point| point.providers.is_none())
        .count();
    assert_eq!(unknown, 1);

    let second = time.keep_pace_until_received(&reports_rx, BACKFILL_POLL);
    assert_eq!(second.period, UsagePeriod::Days30);
    assert!(second.complete, "the stored day completes the period");
    assert!(second.points.iter().all(|point| point.providers.is_some()));
    assert!(second.usd > first.usd, "{} vs {}", second.usd, first.usd);
    assert!(within(second.usd, 4.0), "{}", second.usd);
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_backfill_landing_between_file_events_redelivers_the_incomplete_report() {
    let (root, source) = month_backfill_source("usage-backfill-events", far_day());
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first report arrives");
    assert!(!first.complete, "2026-11-22 is not in the ledger yet");

    let far = root.path.join("p/far.jsonl");
    let streaming = Instant::now();
    let second = loop {
        if let Ok(report) = reports_rx.try_recv() {
            break report;
        }
        assert!(
            streaming.elapsed() < Duration::from_secs(5),
            "the stored day never brought a second report"
        );
        events.send(changed(vec![far.clone()])).unwrap();
        time.settle();
    };
    assert_eq!(second.period, UsagePeriod::Days30);
    assert!(second.complete, "the stored day completes the period");
    assert!(within(second.usd, 4.0), "{}", second.usd);
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_month_request_after_the_rebuild_landed_is_complete() {
    let root = TempRoot::new("usage-rebuild-again");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first report arrives");
    assert!(!first.complete, "the rebuild is still in flight");
    let landed = next_complete_report(&reports_rx, &time);
    assert_eq!(landed.period, UsagePeriod::Days30);
    assert!(landed.complete, "the rebuild completes the month");

    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let reopened = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the reopen gets a report");
    assert!(reopened.complete, "a reopen after the rebuild is complete");
    assert!(within(reopened.usd, landed.usd), "{}", reopened.usd);

    events
        .send(DataEvent::Changed {
            provider: Provider::OpenCode,
            paths: Vec::new(),
        })
        .unwrap();
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let refreshed = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the refresh gets a report");
    assert!(
        refreshed.complete,
        "a refresh after the rebuild is complete"
    );
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_complete_usage_report_gets_no_follow_up_after_the_backfill_lands() {
    let (_root, source) = month_backfill_source("usage-backfill-complete", far_day());
    let (events, reports_rx, snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Hours24))
        .unwrap();

    let report = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the report arrives");
    assert_eq!(report.period, UsagePeriod::Hours24);
    assert!(report.complete);
    assert_eq!(report.points.len(), 24);

    next_matching_snapshot(&snapshots, &time, BACKFILL_POLL, |snapshot| {
        snapshot.month_usd.is_some_and(|usd| within(usd, 4.0))
    });
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_hidden_folder_adds_its_money_to_the_usage_report_without_a_row() {
    let root = TempRoot::new("usage-hidden");
    root.write(
        "p/near.jsonl",
        &dated_session("2026-12-02", "msg_near"),
        Some(epoch("2026-12-02T10:01:00Z")),
    );
    root.write(
        "c--users-x-temp-t3code-claude-title-y/title.jsonl",
        &dated_session("2026-12-02", "msg_title"),
        Some(epoch("2026-12-02T10:02:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = DataSource::new(PriceTable::embedded(), clock, Utc).with_agent(Arc::new(
        ClaudeSpec::new(root.path.clone(), vec!["-t3code-claude-title-".to_string()]),
    ));
    source.cold_scan().expect("the scan succeeds");
    let report = source.usage_report(UsagePeriod::Days7);
    assert!(
        within(report.usd, 8.0),
        "the hidden folder's money must reach the Usage total: {}",
        report.usd
    );
    assert_eq!(report.processed_tokens, 2_000_000);
    let snapshot = source.snapshot();
    assert_eq!(
        snapshot.rows.iter().filter(|row| row.id == "title").count(),
        0
    );
    match &snapshot.collapsed {
        Collapsed::Idle { usd } => {
            assert!(usd.is_some_and(|usd| within(usd, 8.0)), "{usd:?}");
        }
        other => panic!("a hidden session must not make the island running: {other:?}"),
    }
}
