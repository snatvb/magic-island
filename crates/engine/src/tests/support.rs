use super::*;

use chrono::Days;
use chrono::NaiveDate;
use chrono::TimeDelta;
use chrono::TimeZone;
use magic_island_agent_claude::ClaudeSpec;
use magic_island_agent_claude::scan::cold_scan_paths;
use magic_island_agent_claude::store::SessionStore;
use magic_island_agent_opencode::OpenCodeReader;
use magic_island_agent_opencode::OpenCodeSpec;
use magic_island_agent_opencode::OpenCodeStore;
use magic_island_domain::period::Period;
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::memory_floor;
use magic_island_pricing::ModelPrice;
use magic_island_pricing::PriceOverride;
use magic_island_pricing::PriceTable;
use magic_island_settings::PERIOD;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::sync::mpsc::Receiver;
use std::sync::mpsc::Sender;
use std::sync::mpsc::TryRecvError;
use std::thread;
use std::time::SystemTime;

pub(crate) fn outputs<M, S, U, C>(
    on_maintenance: M,
    on_snapshot: S,
    on_usage: U,
    on_compare: C,
) -> Outputs<M, S, U, C>
where
    M: FnMut(&mut DataSource<Utc>),
    S: FnMut(IslandSnapshot),
    U: FnMut(UsageReport),
    C: FnMut(CompareReport),
{
    Outputs {
        on_maintenance,
        on_snapshot,
        on_usage,
        on_compare,
    }
}

pub(crate) fn spawn_loop(
    source: DataSource<Utc>,
    timings: LoopTimings,
) -> (
    Sender<DataEvent>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
    ManualTime,
) {
    let (events, receiver) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            timings,
            outputs(
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
                |_| {},
            ),
        );
    });
    (events, snapshots_rx, handle, time)
}

pub(crate) fn spawn_usage_loop(
    source: DataSource<Utc>,
) -> (
    Sender<DataEvent>,
    Receiver<UsageReport>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
    ManualTime,
) {
    let (events, receiver) = mpsc::channel();
    let (reports, reports_rx) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            loop_timings(0, 10_000),
            outputs(
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                move |report| {
                    let _ = reports.send(report);
                },
                |_| {},
            ),
        )
    });
    (events, reports_rx, snapshots_rx, handle, time)
}

pub(crate) fn spawn_loop_counting(
    source: DataSource<Utc>,
    timings: LoopTimings,
    maintenance: Arc<AtomicUsize>,
) -> (
    Sender<DataEvent>,
    Receiver<IslandSnapshot>,
    thread::JoinHandle<()>,
    ManualTime,
) {
    let (events, receiver) = mpsc::channel();
    let (snapshots, snapshots_rx) = mpsc::channel();
    let time = ManualTime::new();
    let loop_time = time.clone();
    let handle = thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            timings,
            outputs(
                move |_| {
                    maintenance.fetch_add(1, Ordering::SeqCst);
                },
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
                |_| {},
            ),
        )
    });
    (events, snapshots_rx, handle, time)
}

pub(crate) fn loop_timings(batch: u64, idle_rebuild: u64) -> LoopTimings {
    LoopTimings {
        between_snapshots: Duration::ZERO,
        batch: Duration::from_millis(batch),
        idle_rebuild: Duration::from_millis(idle_rebuild),
        ..LoopTimings::default()
    }
}

pub(crate) fn poll_timings(poll: u64) -> LoopTimings {
    LoopTimings {
        between_snapshots: Duration::ZERO,
        batch: Duration::from_millis(20),
        idle_rebuild: Duration::from_millis(10_000),
        poll: Duration::from_millis(poll),
        ..LoopTimings::default()
    }
}

pub(crate) fn next_snapshot(rx: &Receiver<IslandSnapshot>, wait: Duration) -> IslandSnapshot {
    rx.recv_timeout(wait).expect("a snapshot arrives")
}

pub(crate) fn expect_no_snapshot(rx: &Receiver<IslandSnapshot>, time: &ManualTime) {
    time.settle();
    match rx.try_recv() {
        Err(TryRecvError::Empty) => {}
        Ok(snapshot) => panic!("expected no snapshot, got {snapshot:?}"),
        Err(TryRecvError::Disconnected) => {
            panic!("expected no snapshot, the loop returned")
        }
    }
}

pub(crate) fn changed(paths: Vec<PathBuf>) -> DataEvent {
    DataEvent::Changed {
        provider: Provider::Claude,
        paths,
    }
}

pub(crate) fn append_line(path: &Path, line: &str) {
    use std::io::Write;
    let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
    writeln!(file, "{line}").unwrap();
}

pub(crate) fn claude_kept_paths(event: &notify::Event) -> Vec<PathBuf> {
    kept_paths(
        event,
        &ClaudeSpec::new(PathBuf::from("R"), Vec::new())
            .open()
            .watch()
            .filter,
    )
}

pub(crate) fn ms(instant: &str) -> i64 {
    utc(instant).timestamp_millis()
}

pub(crate) fn null_attach(
    _: magic_island_domain::session::Provider,
    spec: &magic_island_domain::agent::WatchSpec,
    _: std::sync::mpsc::Sender<DataEvent>,
) -> Option<Box<dyn notify::Watcher + Send>> {
    spec.folder
        .is_dir()
        .then(|| Box::new(notify::NullWatcher) as Box<dyn notify::Watcher + Send>)
}

pub(crate) fn opencode_spec(db: PathBuf) -> OpenCodeSpec {
    OpenCodeSpec::new(db).with_busy_timeout(LOCK_WAIT)
}

pub(crate) fn opencode_db_in(root: &TempRoot) -> PathBuf {
    root.path.join("opencode.db")
}

pub(crate) fn opencode_source(root: &TempRoot, db: &Path, instant: &str) -> DataSource<Utc> {
    let (_, clock) = movable_clock(utc(instant));
    root.source(clock)
        .with_agent(Arc::new(opencode_spec(db.to_path_buf())))
}

pub(crate) fn completed_opus_answer(
    connection: &rusqlite::Connection,
    id: &str,
    session: &str,
    created: &str,
    updated: &str,
) {
    magic_island_agent_opencode::fixtures::insert_answer(
        connection,
        id,
        session,
        "assistant",
        ms(created),
        ms(updated),
        &magic_island_agent_opencode::fixtures::answer_data(
            ms(created),
            Some(ms(updated)),
            "claude-opus-5-5",
            1_000_000,
            0,
        ),
    )
}

pub(crate) fn k5d_answer(
    created: i64,
    completed: Option<i64>,
    model: &str,
    tokens: &str,
    cost: &str,
) -> String {
    let completed = completed.map_or(String::new(), |at| format!(r#","completed":{at}"#));
    format!(
        r#"{{"time":{{"created":{created}{completed}}},"model":{model},"cost":{cost},"tokens":{tokens}}}"#
    )
}

pub(crate) fn k5d_row_cost(source: &DataSource<Utc>) -> f64 {
    source
        .speed_switches()
        .choices()
        .set(&PERIOD, Period::Days7);
    source
        .snapshot()
        .rows
        .iter()
        .filter(|row| row.provider == Provider::OpenCode)
        .map(|row| row.cost_usd)
        .sum()
}

pub(crate) fn k5d_opus() -> &'static str {
    r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#
}

pub(crate) fn qwen_price(input: f64) -> BTreeMap<String, PriceOverride> {
    let price = ModelPrice {
        input,
        output: 0.0,
        cache_read: Some(0.0),
        cache_write_5m: Some(0.0),
        cache_write_1h: Some(0.0),
        long_context: None,
    };
    BTreeMap::from([("qwen3.8-flash-next".to_string(), price.into())])
}

pub(crate) fn expect_no_report_for(rx: &Receiver<UsageReport>, time: &ManualTime, span: Duration) {
    time.run_in_steps(span, BACKFILL_POLL);
    match rx.try_recv() {
        Err(TryRecvError::Empty) => {}
        Ok(report) => panic!("expected no report, got {report:?}"),
        Err(TryRecvError::Disconnected) => {
            panic!("expected no report, the loop returned")
        }
    }
}

pub(crate) fn month_backfill_source(name: &str, skip: NaiveDate) -> (TempRoot, DataSource<Utc>) {
    let root = TempRoot::new(name);
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: preseeded_ledger(now, &[skip]),
        memory_since: memory_floor(now, &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    (root, source)
}

pub(crate) fn preseeded_ledger(now: DateTime<Utc>, skip: &[NaiveDate]) -> Ledger {
    let prices = PriceTable::embedded();
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    let floor_day = memory_floor(now, &Utc).with_timezone(&Utc).date_naive();
    let mut date = now
        .date_naive()
        .checked_sub_days(Days::new(LEDGER_MONTH_BACKFILL - 1))
        .expect("test dates stay inside the chrono range");
    while date < floor_day {
        if !skip.contains(&date) {
            let (start, end) = day_bounds(date, &Utc);
            ledger.insert(date, LedgerDay::empty(start, end));
        }
        date = date
            .checked_add_days(Days::new(1))
            .expect("test dates stay inside the chrono range");
    }
    ledger
}

const LEDGER_MONTH_BACKFILL: u64 = 30;

pub(crate) fn dated_session(day: &str, message_id: &str) -> String {
    format!(
        "{}\n{}",
        prompt(&format!("{day}T10:00:00.000Z")),
        opus_line(&format!("{day}T10:01:00.000Z"), message_id, "end_turn")
    )
}

pub(crate) fn next_matching_snapshot(
    rx: &Receiver<IslandSnapshot>,
    time: &ManualTime,
    step: Duration,
    wanted: impl Fn(&IslandSnapshot) -> bool,
) -> IslandSnapshot {
    let mut matching = None;
    time.keep_pace_until(step, || {
        matching = rx.try_iter().find(|snapshot| wanted(snapshot));
        matching.is_some()
    });
    matching.expect("keep_pace_until returns only once a snapshot matched")
}

pub(crate) fn filled_ledger<Tz: TimeZone>(
    tz: &Tz,
    from: NaiveDate,
    to: NaiveDate,
    skip: &[NaiveDate],
) -> Ledger {
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let mut date = from;
    while date < to {
        if !skip.contains(&date) {
            let (start, end) = day_bounds(date, tz);
            ledger.insert(date, LedgerDay::empty(start, end));
        }
        date = date.succ_opt().expect("a next day");
    }
    ledger
}

pub(crate) fn day_of(instant: &str) -> NaiveDate {
    utc(instant).date_naive()
}

pub(crate) fn month_truth<Tz: TimeZone>(
    root: &Path,
    db: Option<&Path>,
    tz: &Tz,
    now: DateTime<Utc>,
) -> f64 {
    let today = now.with_timezone(tz).date_naive();
    let first = today - TimeDelta::days(29);
    let (start, _) = day_bounds(first, tz);
    let mut store = SessionStore::new(root.to_path_buf(), Vec::new());
    for path in cold_scan_paths(root, SystemTime::UNIX_EPOCH).expect("the fixture root exists") {
        let _ = store.ingest(&path);
    }
    let mut opencode = OpenCodeStore::default();
    if let Some(db) = db {
        let rows = OpenCodeReader::new(db.to_path_buf(), start)
            .read_since(start)
            .expect("the fixture database reads");
        for row in rows.sessions {
            opencode.apply_session(row);
        }
        for row in rows.answers {
            opencode.apply_answer(row);
        }
    }
    let prices = PriceTable::embedded();
    store
        .sessions()
        .chain(opencode.sessions())
        .map(|session| session.cost_between(&prices, start, now + TimeDelta::days(8)))
        .sum()
}

pub(crate) fn far_day() -> NaiveDate {
    day_of("2026-11-22T00:00:00Z")
}

pub(crate) fn maintenance_count(maintenance: &Arc<AtomicUsize>) -> usize {
    maintenance.load(Ordering::SeqCst)
}

pub(crate) fn numbered_answer(connection: &rusqlite::Connection, session: &str, n: i64) {
    let created = ms("2026-11-25T10:03:00Z") + n * 10;
    magic_island_agent_opencode::fixtures::insert_answer(
        connection,
        &format!("n_{session}_{n:06}"),
        session,
        "assistant",
        created,
        created + 5,
        &magic_island_agent_opencode::fixtures::answer_data(
            created,
            Some(created + 5),
            "claude-opus-5-5",
            1_000_000,
            0,
        ),
    )
}
