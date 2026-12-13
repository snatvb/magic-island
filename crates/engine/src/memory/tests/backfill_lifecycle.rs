use super::*;
use crate::backfill::{
    BackfillMessage, BackfillOutcome, land_backfill_days, receive_thread_backfill,
};
use chrono::TimeDelta;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_domain::agent::{
    Agent, AgentError, AgentSpec, ChangeKind, History, HistoryRequest, ReadReport, ReadWindow,
    WatchSpec,
};
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::memory_floor;
use magic_island_domain::session::{Provider, Session};
use magic_island_ledger::LedgerDay;
use magic_island_pricing::PriceTable;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

#[test]
fn a_dead_backfill_does_not_keep_the_loop_polling() {
    let root = TempRoot::new("dead-backfill");
    let marker = root.path.join("opencode.db");
    fs::write(&marker, b"").expect("marker file");
    let now = utc("2026-12-02T12:00:00Z");
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let clock: Clock = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        now
    });
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(OpenCodeSpec::new(marker)))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[]),
            memory_since: memory_floor(now, &Utc),
        });
    source.backfill_running = true;
    let (events, _snapshots, handle, time) = spawn_loop(source, LoopTimings::default());
    time.run_in_steps(Duration::from_millis(300), BACKFILL_POLL);
    let before = calls.load(Ordering::SeqCst);
    time.run_in_steps(Duration::from_secs(2), BACKFILL_POLL);
    let wakes = calls.load(Ordering::SeqCst) - before;
    drop(events);
    handle.join().expect("the loop ends");
    assert!(
        wakes < 3,
        "with no backfill thread left the loop still wakes {wakes} times in 2 s"
    );
}

#[test]
fn idle_maintenance_does_not_rewrite_the_ledger() {
    let root = TempRoot::new("idle-save");
    let path = root.path.join("days.json");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(path.clone()),
        ledger: preseeded_ledger(now, &[]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("scan");
    source.maintain_ledger();
    let _ = fs::remove_file(&path);
    for _ in 0..5 {
        source.maintain_ledger();
        source.start_ledger_backfill(Instant::now());
    }
    assert!(
        !path.exists(),
        "an idle maintenance tick rewrote the ledger file"
    );
}

#[test]
fn a_save_into_a_blocked_folder_keeps_the_month_in_memory() {
    let root = TempRoot::new("blocked");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let blocker = root.path.join("not-a-folder");
    fs::write(&blocker, b"x").expect("blocker file");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(blocker.join("days.json")),
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    assert!(source.ledger_warned, "the failed save was not reported");
    assert!(within(source.snapshot().month_usd.expect("month"), 4.0));
}

#[cfg(windows)]
#[test]
fn a_held_ledger_file_fails_once_and_the_next_save_lands() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = TempRoot::new("held");
    let path = root.path.join("days.json");
    fs::write(&path, "old").expect("old file");
    let reader = fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1)
        .open(&path)
        .expect("held without delete sharing");
    let held = magic_island_store::write_atomically(&path, "new");
    let temp_left = root.path.join("days.json.tmp").exists();
    drop(reader);
    let later = magic_island_store::write_atomically(&path, "newer");
    let text = fs::read_to_string(&path).expect("file");
    assert!(held.is_err());
    assert!(!temp_left);
    assert!(later.is_ok());
    assert_eq!(text, "newer");
}

#[test]
fn two_starts_run_one_backfill() {
    let root = TempRoot::new("one-backfill");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill(Instant::now());
    source.start_ledger_backfill(Instant::now());
    receive_thread_backfill(&mut source, &rx);
    assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
    source.start_ledger_backfill(Instant::now());
    assert!(!source.backfill_running, "a second backfill started");
    assert!(within(source.snapshot().month_usd.expect("month"), 4.0));
}

#[test]
fn finishing_a_backfill_reports_whether_it_stored_a_new_day() {
    let root = TempRoot::new("finish-stored");
    let now = utc("2026-12-02T12:00:00Z");
    let (start, end) = day_bounds(far_day(), &Utc);
    let day = LedgerDay::empty(start, end);
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    assert!(land_backfill_days(
        &mut source,
        vec![(far_day(), day.clone())]
    ));
    assert!(!land_backfill_days(&mut source, vec![(far_day(), day)]));
    assert!(!land_backfill_days(&mut source, Vec::new()));
}

fn backfill_stop_noted(source: &mut DataSource<Utc>) -> bool {
    let deadline = Instant::now() + Duration::from_secs(1);
    while Instant::now() < deadline {
        if source.note_backfill_stopped(Instant::now()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn a_finished_backfill_thread_stops_the_polling_and_waits_an_hour() {
    let root = TempRoot::new("finished-backfill");
    let now = utc("2026-12-02T12:00:00Z");
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&calls);
    let clock: Clock = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        now
    });
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[day_of("2026-11-22T00:00:00Z")]),
        memory_since: memory_floor(now, &Utc),
    });
    source.backfill_running = true;
    source.backfill_join = Some(std::thread::spawn(|| {}));
    assert!(
        backfill_stop_noted(&mut source),
        "a finished backfill thread was not noticed within one second"
    );
    assert!(!source.backfill_running);
    assert!(
        source
            .backfill_retry
            .is_some_and(|at| at > Instant::now() + Duration::from_secs(3_000)),
        "the hourly retry is not armed"
    );
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill(Instant::now());
    assert!(
        rx.recv_timeout(Duration::from_millis(300)).is_err() && !source.backfill_running,
        "a backfill restarted before the hour"
    );
    source.backfill_running = true;
    let (release, gate) = mpsc::channel::<()>();
    source.backfill_join = Some(std::thread::spawn(move || {
        let _ = gate.recv();
    }));
    assert!(
        !source.note_backfill_stopped(Instant::now()),
        "a live thread counted as dead"
    );
    let (events, _snapshots, handle, time) = spawn_loop(source, LoopTimings::default());
    time.run_in_steps(Duration::from_millis(400), BACKFILL_POLL);
    drop(release);
    time.keep_pace_until(BACKFILL_POLL, || {
        time.waits()
            .last()
            .is_some_and(|wait| *wait > BACKFILL_POLL)
    });
    let before = calls.load(Ordering::SeqCst);
    time.run_in_steps(Duration::from_secs(2), BACKFILL_POLL);
    let wakes = calls.load(Ordering::SeqCst) - before;
    drop(events);
    handle.join().expect("the loop ends");
    assert!(wakes < 3, "the loop still polls: {wakes}");
}

#[test]
fn a_period_switch_before_the_backfill_lands_redelivers_the_new_period() {
    let root = TempRoot::new("usage-backfill-switch");
    root.write(
        "p/near.jsonl",
        &dated_session("2026-11-27", "msg_near"),
        Some(epoch("2026-11-27T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let (history, release) = GatedHistory::new(&root.path);
    let mut source = DataSource::new(PriceTable::embedded(), clock, Utc)
        .with_agent(Arc::new(history))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(
                now,
                &[
                    day_of("2026-11-25T00:00:00Z"),
                    day_of("2026-11-27T00:00:00Z"),
                ],
            ),
            memory_since: memory_floor(now, &Utc),
        });
    source.cold_scan().expect("the scan succeeds");
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days7))
        .unwrap();

    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the weekly report arrives");
    assert_eq!(first.period, UsagePeriod::Days7);
    assert!(first.complete, "the seven days come from memory");

    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let second = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the monthly report arrives");
    assert_eq!(second.period, UsagePeriod::Days30);
    assert!(!second.complete);

    drop(release);
    let third = time.keep_pace_until_received(&reports_rx, BACKFILL_POLL);
    assert_eq!(third.period, UsagePeriod::Days30);
    assert!(third.complete, "the stored day completes the month");
    assert!(within(third.usd, 4.0), "{}", third.usd);
    expect_no_report_for(&reports_rx, &time, Duration::from_millis(500));
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_day_is_saved_before_the_backfill_ends_and_is_not_planned_again() {
    let root = TempRoot::new("backfill-progress");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    root.write(
        "p/second.jsonl",
        &dated_session("2026-11-23", "msg_second"),
        Some(epoch("2026-11-23T10:01:00Z")),
    );
    let path = ledger_file(&root, "progress");
    let now = utc("2026-12-02T12:00:00Z");
    let missing = [far_day(), utc("2026-11-23T00:00:00Z").date_naive()];
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(path.clone()),
        ledger: preseeded_ledger(now, &missing),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (tx, rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.start_ledger_backfill(Instant::now());
    let first = rx.recv_timeout(Duration::from_secs(5)).expect("a backfill");
    let BackfillMessage::Day { date, .. } = &first else {
        panic!("the first message is not a day: {first:?}");
    };
    let saved_date = *date;
    assert_eq!(saved_date, missing[1], "the newest day comes first");
    source.receive_backfill(first, Instant::now());
    let saved = Ledger::from_json(&fs::read_to_string(&path).expect("the day is saved"))
        .expect("the saved ledger parses");
    assert!(
        saved.contains_day(saved_date, &Utc),
        "the first day was not saved"
    );

    let (_, reopen_clock) = movable_clock(now);
    let mut reopened = root.source(reopen_clock).with_ledger(LedgerConfig {
        path: Some(path.clone()),
        ledger: saved,
        memory_since: memory_floor(now, &Utc),
    });
    reopened.cold_scan().expect("the scan succeeds");
    let planned = reopened.sync_plan(now).expect("a plan").backfill_dates;
    assert!(
        !planned.contains(&saved_date),
        "the saved day is planned again: {planned:?}"
    );
    assert_eq!(
        planned,
        [missing[0]],
        "the unsaved day is not planned: {planned:?}"
    );
    receive_thread_backfill(&mut source, &rx);
}

#[test]
fn a_day_counted_before_a_recount_is_ignored_and_its_end_does_not_hold_the_next_start() {
    let root = TempRoot::new("stale-generation");
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[far_day()]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    let (tx, _rx) = mpsc::channel();
    source.attach_backfill_tx(tx);
    source.backfill_running = true;
    let generation = source.backfill_generation;
    source.recount_ledger();
    let (start, end) = day_bounds(far_day(), &Utc);
    source.receive_backfill(
        BackfillMessage::Day {
            generation,
            date: far_day(),
            day: LedgerDay::empty(start, end),
        },
        Instant::now(),
    );
    assert!(
        !source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(far_day(), &Utc)),
        "a day counted before the recount was stored"
    );
    source.receive_backfill(
        BackfillMessage::Done {
            generation,
            outcome: BackfillOutcome::Finished,
        },
        Instant::now(),
    );
    assert!(!source.backfill_running);
    source.start_ledger_backfill(Instant::now());
    assert!(
        source.backfill_running,
        "the backfill waited for the retry after a recount"
    );
}

const GATE_LIMIT: Duration = Duration::from_secs(10);

struct GatedHistory {
    inner: ClaudeSpec,
    gate: Mutex<mpsc::Receiver<()>>,
}

impl GatedHistory {
    fn new(root: &Path) -> (GatedHistory, mpsc::Sender<()>) {
        let (release, gate) = mpsc::channel();
        let history = GatedHistory {
            inner: ClaudeSpec::new(root.to_path_buf(), Vec::new()),
            gate: Mutex::new(gate),
        };
        (history, release)
    }
}

impl AgentSpec for GatedHistory {
    fn provider(&self) -> Provider {
        self.inner.provider()
    }

    fn history(&self, request: HistoryRequest) -> Result<History, AgentError> {
        let _ = self
            .gate
            .lock()
            .expect("the gate lock")
            .recv_timeout(GATE_LIMIT);
        self.inner.history(request)
    }

    fn open(&self) -> Box<dyn Agent> {
        self.inner.open()
    }
}

#[derive(Clone)]
struct StalledHistory;

impl AgentSpec for StalledHistory {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn history(&self, _request: HistoryRequest) -> Result<History, AgentError> {
        std::thread::sleep(Duration::from_secs(1));
        Err(AgentError::new("history stalled"))
    }

    fn open(&self) -> Box<dyn Agent> {
        Box::new(QuietAgent)
    }
}

struct QuietAgent;

impl Agent for QuietAgent {
    fn provider(&self) -> Provider {
        Provider::Codex
    }

    fn watch(&self) -> WatchSpec {
        WatchSpec {
            folder: PathBuf::from("quiet"),
            recursive: false,
            follows_folder: false,
            filter: Arc::new(|_: ChangeKind, _: &Path| false),
            label: "quiet".to_string(),
            target: PathBuf::from("quiet"),
        }
    }

    fn present(&self) -> bool {
        true
    }

    fn absent(&self) -> bool {
        false
    }

    fn sessions(&self) -> Box<dyn Iterator<Item = &Session> + '_> {
        Box::new(std::iter::empty())
    }

    fn read_window(&mut self, _window: ReadWindow) -> Result<ReadReport, AgentError> {
        Ok(ReadReport::default())
    }

    fn read_changes(&mut self, paths: Vec<PathBuf>, _window: ReadWindow) -> usize {
        paths.len()
    }

    fn forget_inactive(&mut self, _before: DateTime<Utc>, _now: DateTime<Utc>) -> usize {
        0
    }
}

#[test]
fn a_backfill_end_that_stores_no_day_redelivers_the_report_that_moved_on() {
    let now = utc("2026-12-02T12:00:00Z");
    let (seconds, clock) = movable_clock(now);
    let source = DataSource::new(PriceTable::embedded(), clock, Utc)
        .with_agent(Arc::new(StalledHistory))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[far_day()]),
            memory_since: memory_floor(now, &Utc),
        });
    let mut source = source;
    source.cold_scan().expect("the scan succeeds");
    let (events, reports_rx, _snapshots, handle, time) = spawn_usage_loop(source);
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    let first = reports_rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the first report arrives");
    assert!(
        !first.complete,
        "the missing day makes the report incomplete"
    );
    seconds.store((now + TimeDelta::days(1)).timestamp(), Ordering::SeqCst);
    let second = time.keep_pace_until_received(&reports_rx, BACKFILL_POLL);
    assert!(!second.complete);
    assert_ne!(second, first);
    drop(events);
    handle.join().expect("the loop thread ends");
}
