use super::*;
use magic_island_domain::compare::CompareQuery;
use magic_island_island::compare::CompareReport;
use std::thread;

fn compare_query(period: UsagePeriod) -> CompareQuery {
    CompareQuery {
        period,
        model: None,
        against: Vec::new(),
    }
}

fn spawn_compare_loop(
    source: DataSource<Utc>,
) -> (
    Sender<DataEvent>,
    Receiver<CompareReport>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
) {
    let (events, receiver) = mpsc::channel();
    let (reports, reports_rx) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            RealTime,
            loop_timings(0, 10_000),
            outputs(
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
            ),
        )
    });
    (events, reports_rx, snapshots_rx, handle)
}

#[test]
fn a_compare_request_answers_with_a_report_for_that_query() {
    let (root, clock) = usage_fixture_root("compare-request");
    let (events, receiver) = mpsc::channel();
    events
        .send(changed(vec![root.path.join("p/a.jsonl")]))
        .unwrap();
    events
        .send(DataEvent::CompareRequested(compare_query(
            UsagePeriod::Hours24,
        )))
        .unwrap();
    let (reports, reports_rx) = mpsc::channel();
    let handle = thread::spawn(move || {
        run_loop(
            root.source(clock),
            receiver,
            RealTime,
            loop_timings(20, 10_000),
            outputs(
                |_| {},
                |_| {},
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
            ),
        )
    });

    let report = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("a report arrives");
    assert_eq!(report.query.period, UsagePeriod::Hours24);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn an_incomplete_compare_report_is_recomputed_when_the_backfill_lands() {
    let (_root, source) = month_backfill_source("compare-backfill-follow", far_day());
    let (events, reports_rx, _snapshots, handle) = spawn_compare_loop(source);
    events
        .send(DataEvent::CompareRequested(compare_query(
            UsagePeriod::Days30,
        )))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first report arrives");
    assert!(!first.complete, "2026-11-22 is not in the ledger yet");
    let second = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the stored day brings a second report");
    assert!(second.complete, "the stored day completes the period");
    drop(events);
    handle.join().expect("the loop thread ends");
}
