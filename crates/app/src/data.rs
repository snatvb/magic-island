use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, TimeZone, Utc};
use notify::Watcher;

use agent_island_core::island::{IslandSnapshot, build_snapshot, week_start};
use agent_island_core::limits::LimitWindow;
use agent_island_core::pricing::PriceTable;
use agent_island_core::scan::{cold_scan_paths, ingest_order};
use agent_island_core::store::SessionStore;

pub type Clock = Box<dyn Fn() -> DateTime<Utc> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanReport {
    pub files: usize,
    pub elapsed: Duration,
}

pub struct DataSource<Tz: TimeZone> {
    store: SessionStore,
    prices: PriceTable,
    limits: Vec<LimitWindow>,
    clock: Clock,
    tz: Tz,
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn new(store: SessionStore, prices: PriceTable, clock: Clock, tz: Tz) -> DataSource<Tz> {
        DataSource {
            store,
            prices,
            limits: Vec::new(),
            clock,
            tz,
        }
    }

    pub fn root(&self) -> &Path {
        self.store.root()
    }

    pub fn cold_scan(&mut self) -> io::Result<ScanReport> {
        let started = Instant::now();
        let since = SystemTime::from(week_start((self.clock)(), &self.tz));
        let paths = cold_scan_paths(self.store.root(), since)?;
        for path in &paths {
            let _ = self.store.ingest(path);
        }
        Ok(ScanReport {
            files: paths.len(),
            elapsed: started.elapsed(),
        })
    }

    pub fn ingest_changed(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        let ordered = ingest_order(self.store.root(), paths);
        let count = ordered.len();
        for path in ordered {
            let _ = self.store.ingest(&path);
        }
        count
    }

    pub fn set_limits(&mut self, limits: Vec<LimitWindow>) {
        self.limits = limits;
    }

    pub fn snapshot(&self) -> IslandSnapshot {
        build_snapshot(
            self.store.sessions(),
            &self.prices,
            &self.limits,
            (self.clock)(),
            &self.tz,
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DataEvent {
    FilesChanged(Vec<PathBuf>),
    Limits(Vec<LimitWindow>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopTimings {
    pub batch: Duration,
    pub idle_rebuild: Duration,
}

impl Default for LoopTimings {
    fn default() -> LoopTimings {
        LoopTimings {
            batch: Duration::from_millis(250),
            idle_rebuild: Duration::from_secs(30),
        }
    }
}

pub fn changed_logs(event: &notify::Event) -> Vec<PathBuf> {
    match event.kind {
        notify::EventKind::Create(_) | notify::EventKind::Modify(_) => event
            .paths
            .iter()
            .filter(|path| path.extension() == Some(OsStr::new("jsonl")))
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

pub fn cold_scan_message(root: &Path, result: &io::Result<ScanReport>) -> String {
    match result {
        Ok(report) => {
            format!(
                "cold scan: {} files, {} ms",
                report.files,
                report.elapsed.as_millis()
            )
        }
        Err(error) => format!("logs folder not readable: {}: {error}", root.display()),
    }
}

pub fn update_message(files: usize, elapsed: Duration) -> String {
    format!("update: {files} files, {} ms", elapsed.as_millis())
}

fn add_event_paths(set: &mut BTreeSet<PathBuf>, event: &DataEvent) {
    if let DataEvent::FilesChanged(paths) = event {
        set.extend(paths.iter().cloned());
    }
}

fn remember_limits(latest: &mut Option<Vec<LimitWindow>>, event: &DataEvent) {
    if let DataEvent::Limits(windows) = event {
        *latest = Some(windows.clone());
    }
}

pub fn run_loop<Tz: TimeZone>(
    mut source: DataSource<Tz>,
    events: Receiver<DataEvent>,
    timings: LoopTimings,
    mut on_snapshot: impl FnMut(IslandSnapshot),
) {
    let mut last = source.snapshot();
    on_snapshot(last.clone());
    loop {
        let first = match events.recv_timeout(timings.idle_rebuild) {
            Ok(event) => event,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let snapshot = source.snapshot();
                if snapshot != last {
                    on_snapshot(snapshot.clone());
                    last = snapshot;
                }
                continue;
            }
        };
        let started = Instant::now();
        let deadline = started + timings.batch;
        let mut paths: BTreeSet<PathBuf> = BTreeSet::new();
        let mut latest_limits: Option<Vec<LimitWindow>> = None;
        add_event_paths(&mut paths, &first);
        remember_limits(&mut latest_limits, &first);
        let mut disconnected = false;
        loop {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            match events.recv_timeout(deadline - now) {
                Ok(event) => {
                    add_event_paths(&mut paths, &event);
                    remember_limits(&mut latest_limits, &event);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        if let Some(windows) = latest_limits {
            source.set_limits(windows);
        }
        let count = source.ingest_changed(paths);
        let snapshot = source.snapshot();
        eprintln!("{}", update_message(count, started.elapsed()));
        if snapshot != last {
            on_snapshot(snapshot.clone());
            last = snapshot;
        }
        if disconnected {
            return;
        }
    }
}

fn attach_watcher(root: &Path, events: Sender<DataEvent>) -> Option<notify::RecommendedWatcher> {
    let outcome = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result {
            let paths = changed_logs(&event);
            if !paths.is_empty() {
                let _ = events.send(DataEvent::FilesChanged(paths));
            }
        }
    })
    .and_then(|mut watcher| {
        watcher
            .watch(root, notify::RecursiveMode::Recursive)
            .map(|()| watcher)
    });
    match outcome {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            eprintln!("watching logs failed: {}: {error}", root.display());
            None
        }
    }
}

fn run_data_thread<Tz: TimeZone>(
    mut source: DataSource<Tz>,
    root: PathBuf,
    events: Receiver<DataEvent>,
    watcher_events: Sender<DataEvent>,
    on_snapshot: impl FnMut(IslandSnapshot),
) {
    let _watcher = attach_watcher(&root, watcher_events);
    eprintln!("{}", cold_scan_message(&root, &source.cold_scan()));
    run_loop(source, events, LoopTimings::default(), on_snapshot);
}

pub fn spawn_data_thread<Tz>(
    source: DataSource<Tz>,
    on_snapshot: impl FnMut(IslandSnapshot) + Send + 'static,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let (sender, receiver) = mpsc::channel();
    let watcher_events = sender.clone();
    let root = source.root().to_path_buf();
    std::thread::Builder::new()
        .name("data".to_string())
        .spawn(move || {
            run_data_thread(source, root, receiver, watcher_events, on_snapshot);
        })?;
    Ok(sender)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dump::render_snapshot;
    use agent_island_core::island::{Collapsed, LimitRing};
    use agent_island_core::limits::LimitKind;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::UNIX_EPOCH;

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("agent-island-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempRoot { path }
        }

        fn missing(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("agent-island-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            TempRoot { path }
        }

        fn write(&self, relative: &str, content: &str, modified: Option<SystemTime>) {
            let path = self.path.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, format!("{content}\n")).unwrap();
            if let Some(modified) = modified {
                let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
                file.set_modified(modified).unwrap();
            }
        }

        fn source(&self, clock: Clock) -> DataSource<Utc> {
            DataSource::new(
                SessionStore::new(self.path.clone(), Vec::new()),
                PriceTable::embedded(),
                clock,
                Utc,
            )
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn epoch(instant: &str) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(utc(instant).timestamp() as u64)
    }

    fn movable_clock(initial: DateTime<Utc>) -> (Arc<AtomicI64>, Clock) {
        let seconds = Arc::new(AtomicI64::new(initial.timestamp()));
        let shared = Arc::clone(&seconds);
        let clock: Clock = Box::new(move || {
            DateTime::from_timestamp(shared.load(Ordering::SeqCst), 0)
                .expect("test timestamps are inside the chrono range")
        });
        (seconds, clock)
    }

    fn prompt(seconds: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{seconds}","message":{{"role":"user","content":"Go"}}}}"#
        )
    }

    fn assistant(
        seconds: &str,
        message_id: &str,
        model: &str,
        stop_reason: &str,
        input: u64,
        output: u64,
    ) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{seconds}","requestId":"req_1","message":{{"id":"{message_id}","model":"{model}","stop_reason":"{stop_reason}","usage":{{"input_tokens":{input},"output_tokens":{output}}}}}}}"#
        )
    }

    fn opus_line(seconds: &str, message_id: &str, stop_reason: &str) -> String {
        assistant(
            seconds,
            message_id,
            "claude-opus-5-5",
            stop_reason,
            1_000_000,
            0,
        )
    }

    fn within(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 1e-9
    }

    #[test]
    fn a_cold_scan_reads_fresh_files_and_their_sessions_reach_the_snapshot() {
        let root = TempRoot::new("scan-fresh");
        let a = format!(
            "{}\n{}",
            prompt("2026-11-25T06:05:00.000Z"),
            opus_line("2026-11-25T06:06:00.000Z", "msg_a", "end_turn")
        );
        let b = format!(
            "{}\n{}",
            prompt("2026-11-25T07:00:00.000Z"),
            opus_line("2026-11-25T07:01:00.000Z", "msg_b", "end_turn")
        );
        root.write("p/a.jsonl", &a, None);
        root.write("p/b.jsonl", &b, None);
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock);

        let report = source.cold_scan().expect("scan succeeds");
        assert_eq!(report.files, 2);

        let snapshot = source.snapshot();
        let names: Vec<String> = snapshot.rows.iter().map(|row| row.name.clone()).collect();
        assert_eq!(names, vec!["b".to_string(), "a".to_string()]);
        assert!(within(snapshot.today_usd, 8.0), "{:?}", snapshot.today_usd);
    }

    #[test]
    fn a_file_from_before_the_week_is_never_read() {
        let root = TempRoot::new("scan-old");
        let content = opus_line("2026-11-25T06:05:00.000Z", "msg_a", "end_turn");
        root.write("p/old.jsonl", &content, Some(epoch("2026-11-19T12:00:00Z")));
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock);

        let report = source.cold_scan().expect("scan succeeds");
        assert_eq!(report.files, 0);
        assert!(within(source.snapshot().today_usd, 0.0));
    }

    #[test]
    fn the_main_file_is_read_first_so_a_later_subagent_response_closes_the_turn() {
        let root = TempRoot::new("scan-order");
        let main = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
        );
        let sub = assistant(
            "2026-11-25T10:30:00.000Z",
            "msg_s",
            "claude-opus-5-5",
            "end_turn",
            0,
            0,
        );
        root.write("p/s1.jsonl", &main, Some(epoch("2026-11-24T00:00:02Z")));
        root.write(
            "p/s1/subagents/a.jsonl",
            &sub,
            Some(epoch("2026-11-24T00:00:01Z")),
        );
        let (_, clock) = movable_clock(utc("2026-11-25T10:35:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let snapshot = source.snapshot();
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].running_since, None);
    }

    #[test]
    fn the_snapshot_reads_the_clock_on_every_call() {
        let root = TempRoot::new("clock-per-call");
        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
        );
        root.write("p/s1.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let early = source.snapshot();
        assert_eq!(
            early.rows[0].running_since,
            Some(utc("2026-11-25T10:00:00Z"))
        );

        seconds.store(utc("2026-11-25T10:20:00Z").timestamp(), Ordering::SeqCst);
        let late = source.snapshot();
        assert_eq!(late.rows[0].running_since, None);
    }

    #[test]
    fn set_limits_shows_a_ring_and_a_bar() {
        let root = TempRoot::new("limits-set");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let mut source = root.source(clock);
        source.set_limits(vec![LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            window_minutes: 300,
            resets_at: utc("2026-11-25T11:00:00Z"),
        }]);

        let snapshot = source.snapshot();
        assert_eq!(snapshot.bars.len(), 1);
        assert_eq!(snapshot.bars[0].kind, LimitKind::FiveHour);
        assert_eq!(
            snapshot.ring,
            Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 60.0,
            })
        );
    }

    #[test]
    fn replacing_limits_with_an_empty_list_empties_the_snapshot() {
        let root = TempRoot::new("limits-empty");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let mut source = root.source(clock);
        source.set_limits(vec![LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            window_minutes: 300,
            resets_at: utc("2026-11-25T11:00:00Z"),
        }]);
        source.set_limits(Vec::new());

        let snapshot = source.snapshot();
        assert!(snapshot.bars.is_empty());
        assert_eq!(snapshot.ring, None);
    }

    #[test]
    fn a_missing_root_fails_the_scan_but_the_snapshot_still_works() {
        let root = TempRoot::missing("no-root");
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock);

        assert!(source.cold_scan().is_err());
        let snapshot = source.snapshot();
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        assert!(snapshot.rows.is_empty());
        assert!(render_snapshot(&snapshot).starts_with("collapsed idle today=$0.00\n"));
    }

    use std::thread;

    use notify::event::{AccessKind, CreateKind, DataChange, ModifyKind, RemoveKind, RenameMode};

    fn loop_timings(batch: u64, idle_rebuild: u64) -> LoopTimings {
        LoopTimings {
            batch: Duration::from_millis(batch),
            idle_rebuild: Duration::from_millis(idle_rebuild),
        }
    }

    fn spawn_loop(
        source: DataSource<Utc>,
        timings: LoopTimings,
    ) -> (
        Sender<DataEvent>,
        Receiver<IslandSnapshot>,
        thread::JoinHandle<()>,
    ) {
        let (events, receiver) = mpsc::channel();
        let (snapshots, snapshots_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            run_loop(source, receiver, timings, move |snapshot| {
                let _ = snapshots.send(snapshot);
            });
        });
        (events, snapshots_rx, handle)
    }

    fn next_snapshot(rx: &Receiver<IslandSnapshot>, wait: Duration) -> IslandSnapshot {
        rx.recv_timeout(wait).expect("a snapshot arrives")
    }

    fn expect_no_snapshot(rx: &Receiver<IslandSnapshot>, wait: Duration) {
        match rx.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(snapshot) => panic!("expected no snapshot, got {snapshot:?}"),
            Err(RecvTimeoutError::Disconnected) => {
                panic!("expected no snapshot, the loop returned")
            }
        }
    }

    fn append_line(path: &Path, line: &str) {
        use std::io::Write;
        let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
        writeln!(file, "{line}").unwrap();
    }

    fn changed(paths: Vec<PathBuf>) -> DataEvent {
        DataEvent::FilesChanged(paths)
    }

    fn notify_event(kind: notify::EventKind, names: &[&str]) -> notify::Event {
        let mut event = notify::Event::new(kind);
        for name in names {
            event = event.add_path(PathBuf::from(name));
        }
        event
    }

    fn spawned_source(
        root: &TempRoot,
        instant: &str,
    ) -> (Sender<DataEvent>, Receiver<IslandSnapshot>) {
        let (_, clock) = movable_clock(utc(instant));
        let (snapshots, snapshots_rx) = mpsc::channel();
        let events = spawn_data_thread(root.source(clock), move |snapshot| {
            let _ = snapshots.send(snapshot);
        })
        .expect("the data thread starts");
        (events, snapshots_rx)
    }

    #[test]
    fn the_default_timings_batch_a_quarter_second_and_rebuild_every_half_minute() {
        let timings = LoopTimings::default();
        assert_eq!(timings.batch, Duration::from_millis(250));
        assert_eq!(timings.idle_rebuild, Duration::from_secs(30));
    }

    #[test]
    fn a_content_change_keeps_only_the_jsonl_paths() {
        let event = notify_event(
            notify::EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            &["a.jsonl", "b.txt"],
        );
        assert_eq!(changed_logs(&event), [PathBuf::from("a.jsonl")]);
    }

    #[test]
    fn a_created_file_keeps_its_jsonl_path() {
        let event = notify_event(notify::EventKind::Create(CreateKind::File), &["a.jsonl"]);
        assert_eq!(changed_logs(&event), [PathBuf::from("a.jsonl")]);
    }

    #[test]
    fn a_rename_keeps_its_jsonl_path() {
        let event = notify_event(
            notify::EventKind::Modify(ModifyKind::Name(RenameMode::To)),
            &["a.jsonl"],
        );
        assert_eq!(changed_logs(&event), [PathBuf::from("a.jsonl")]);
    }

    #[test]
    fn a_removed_file_reports_nothing() {
        let event = notify_event(notify::EventKind::Remove(RemoveKind::File), &["a.jsonl"]);
        assert!(changed_logs(&event).is_empty());
    }

    #[test]
    fn an_access_event_reports_nothing() {
        let event = notify_event(notify::EventKind::Access(AccessKind::Any), &["a.jsonl"]);
        assert!(changed_logs(&event).is_empty());
    }

    #[test]
    fn the_any_and_other_kinds_report_nothing() {
        let any = notify_event(notify::EventKind::Any, &["a.jsonl"]);
        assert!(changed_logs(&any).is_empty());
        let other = notify_event(notify::EventKind::Other, &["a.jsonl"]);
        assert!(changed_logs(&other).is_empty());
    }

    #[test]
    fn an_any_modify_keeps_the_event_path_order() {
        let event = notify_event(
            notify::EventKind::Modify(ModifyKind::Any),
            &["b.jsonl", "a.jsonl"],
        );
        assert_eq!(
            changed_logs(&event),
            [PathBuf::from("b.jsonl"), PathBuf::from("a.jsonl")]
        );
    }

    #[test]
    fn a_successful_cold_scan_reports_files_and_milliseconds() {
        let report: io::Result<ScanReport> = Ok(ScanReport {
            files: 6,
            elapsed: Duration::from_millis(1500),
        });
        assert_eq!(
            cold_scan_message(Path::new("R"), &report),
            "cold scan: 6 files, 1500 ms"
        );
    }

    #[test]
    fn a_failed_cold_scan_names_the_root_and_the_error() {
        let report: io::Result<ScanReport> = Err(io::Error::other("boom"));
        assert_eq!(
            cold_scan_message(Path::new("R"), &report),
            "logs folder not readable: R: boom"
        );
    }

    #[test]
    fn an_update_reports_files_and_milliseconds() {
        assert_eq!(
            update_message(2, Duration::from_millis(999)),
            "update: 2 files, 999 ms"
        );
    }

    #[test]
    fn ingest_changed_reads_a_line_appended_after_the_cold_scan() {
        let root = TempRoot::new("ingest-append");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
        );
        let count = source.ingest_changed([file]);

        assert_eq!(count, 1);
        assert!(
            within(source.snapshot().today_usd, 4.0),
            "{:?}",
            source.snapshot().today_usd
        );
    }

    #[test]
    fn ingest_changed_skips_a_missing_file_and_reads_the_rest() {
        let root = TempRoot::new("ingest-missing");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
        );
        let count = source.ingest_changed(vec![root.path.join("p/missing.jsonl"), file]);

        assert_eq!(count, 2);
        assert!(
            within(source.snapshot().today_usd, 4.0),
            "{:?}",
            source.snapshot().today_usd
        );
    }

    #[test]
    fn ingest_changed_counts_a_repeated_path_once() {
        let root = TempRoot::new("ingest-repeat");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
        );
        let count = source.ingest_changed(vec![file.clone(), file.clone(), file]);

        assert_eq!(count, 1);
        assert!(within(source.snapshot().today_usd, 4.0));
    }

    #[test]
    fn ingest_changed_reads_a_file_written_after_the_cold_scan() {
        let root = TempRoot::new("ingest-new-file");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:01:00.000Z"),
            opus_line("2026-11-25T10:03:00.000Z", "msg_s9", "end_turn")
        );
        root.write("q/s9.jsonl", &content, None);
        let count = source.ingest_changed([root.path.join("q/s9.jsonl")]);

        assert_eq!(count, 1);
        assert!(
            within(source.snapshot().today_usd, 4.0),
            "{:?}",
            source.snapshot().today_usd
        );
    }

    #[test]
    fn ingest_changed_reads_a_main_file_before_its_subagent() {
        let root = TempRoot::new("ingest-order");
        let main = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
        );
        root.write("p/s1.jsonl", &main, None);
        root.write(
            "p/s1/subagents/a.jsonl",
            &assistant(
                "2026-11-25T10:30:00.000Z",
                "msg_s",
                "claude-opus-5-5",
                "end_turn",
                0,
                0,
            ),
            None,
        );
        let (_, clock) = movable_clock(utc("2026-11-25T10:35:00Z"));
        let mut source = root.source(clock);

        let count = source.ingest_changed(vec![
            root.path.join("p/s1/subagents/a.jsonl"),
            root.path.join("p/s1.jsonl"),
        ]);

        assert_eq!(count, 2);
        let snapshot = source.snapshot();
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].running_since, None);
    }

    #[test]
    fn the_loop_delivers_the_initial_snapshot_and_returns_when_the_sender_drops() {
        let root = TempRoot::new("loop-initial");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let (events, snapshots, handle) = spawn_loop(root.source(clock), loop_timings(50, 10_000));

        let initial = next_snapshot(&snapshots, Duration::from_millis(300));
        assert!(within(initial.today_usd, 0.0));
        expect_no_snapshot(&snapshots, Duration::from_millis(300));

        drop(events);
        let started = Instant::now();
        handle.join().expect("the loop thread ends");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the loop thread took {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_loop_delivers_an_appended_line_after_an_event() {
        let root = TempRoot::new("loop-append");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 10_000));
        assert!(within(
            next_snapshot(&snapshots, Duration::from_secs(2)).today_usd,
            0.0
        ));

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:04:00.000Z", "msg_a", "end_turn"),
        );
        events.send(changed(vec![file])).unwrap();

        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn events_in_one_window_become_a_single_snapshot() {
        let root = TempRoot::new("loop-batch");
        for name in ["a", "b", "c"] {
            root.write(
                &format!("p/{name}.jsonl"),
                &prompt("2026-11-25T10:00:00.000Z"),
                None,
            );
        }
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(300, 10_000));
        next_snapshot(&snapshots, Duration::from_secs(2));

        for (index, name) in ["a", "b", "c"].iter().enumerate() {
            let file = root.path.join(format!("p/{name}.jsonl"));
            append_line(
                &file,
                &opus_line(
                    &format!("2026-11-25T10:0{index}:00.000Z"),
                    &format!("msg_{name}"),
                    "end_turn",
                ),
            );
            events.send(changed(vec![file])).unwrap();
            thread::sleep(Duration::from_millis(50));
        }

        let batched = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(batched.today_usd, 12.0), "{:?}", batched.today_usd);
        expect_no_snapshot(&snapshots, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn events_in_separate_windows_become_separate_snapshots() {
        let root = TempRoot::new("loop-separate");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 10_000));
        next_snapshot(&snapshots, Duration::from_secs(2));

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn"),
        );
        events.send(changed(vec![file.clone()])).unwrap();
        thread::sleep(Duration::from_millis(300));
        append_line(
            &file,
            &opus_line("2026-11-25T10:03:00.000Z", "msg_b", "end_turn"),
        );
        events.send(changed(vec![file])).unwrap();

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(first.today_usd, 4.0), "{:?}", first.today_usd);
        let second = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(second.today_usd, 8.0), "{:?}", second.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn an_event_for_a_file_without_new_lines_delivers_nothing() {
        let root = TempRoot::new("loop-unchanged");
        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn")
        );
        root.write("p/s1.jsonl", &content, None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 10_000));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(initial.today_usd, 4.0));

        events
            .send(changed(vec![root.path.join("p/s1.jsonl")]))
            .unwrap();
        expect_no_snapshot(&snapshots, Duration::from_millis(400));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn an_event_for_a_missing_path_does_not_stop_the_next_update() {
        let root = TempRoot::new("loop-missing");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 10_000));
        next_snapshot(&snapshots, Duration::from_secs(2));

        events
            .send(changed(vec![root.path.join("p/gone.jsonl")]))
            .unwrap();
        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
        );
        events.send(changed(vec![file])).unwrap();

        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_clock_move_closes_a_running_turn_without_events() {
        let root = TempRoot::new("loop-idle-rule");
        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
        );
        root.write("p/s1.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 50));

        let running = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(
            running.rows[0].running_since,
            Some(utc("2026-11-25T10:00:00Z"))
        );

        seconds.store(utc("2026-11-25T10:20:00Z").timestamp(), Ordering::SeqCst);
        let settled = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(settled.rows[0].running_since, None);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn timeouts_do_not_re_deliver_an_unchanged_snapshot() {
        let root = TempRoot::new("loop-timeout-equal");
        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn")
        );
        root.write("p/s1.jsonl", &content, None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 20));

        let initial = next_snapshot(&snapshots, Duration::from_millis(300));
        assert!(within(initial.today_usd, 4.0));
        expect_no_snapshot(&snapshots, Duration::from_millis(300));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_sender_dropped_during_a_batch_still_delivers_that_batch() {
        let root = TempRoot::new("loop-drop-mid-batch");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let source = root.source(clock);
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(500, 10_000));
        assert!(within(
            next_snapshot(&snapshots, Duration::from_secs(2)).today_usd,
            0.0
        ));

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:04:00.000Z", "msg_a", "end_turn"),
        );
        events.send(changed(vec![file])).unwrap();
        drop(events);

        let batched = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(batched.today_usd, 4.0), "{:?}", batched.today_usd);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn the_data_thread_reports_a_line_appended_to_a_watched_file() {
        let root = TempRoot::new("thread-append");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (events, snapshots) = spawned_source(&root, "2026-11-25T10:05:00Z");

        let initial = next_snapshot(&snapshots, Duration::from_secs(5));
        assert!(within(initial.today_usd, 0.0), "{:?}", initial.today_usd);

        append_line(
            &root.path.join("p/s1.jsonl"),
            &opus_line("2026-11-25T10:04:00.000Z", "msg_w", "end_turn"),
        );
        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
        drop(events);
    }

    #[test]
    fn the_data_thread_reports_a_file_written_into_a_new_folder() {
        let root = TempRoot::new("thread-new-folder");
        let (events, snapshots) = spawned_source(&root, "2026-11-25T10:05:00Z");
        let initial = next_snapshot(&snapshots, Duration::from_secs(5));
        assert!(within(initial.today_usd, 0.0));

        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:03:00.000Z"),
            opus_line("2026-11-25T10:04:00.000Z", "msg_n", "end_turn")
        );
        root.write("newproj/s2.jsonl", &content, None);
        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
        drop(events);
    }

    #[test]
    fn the_data_thread_serves_an_idle_snapshot_without_a_root() {
        let root = TempRoot::missing("thread-no-root");
        let (events, snapshots) = spawned_source(&root, "2026-11-25T10:05:00Z");

        let snapshot = next_snapshot(&snapshots, Duration::from_secs(5));
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        drop(events);
    }

    #[test]
    fn the_data_thread_is_named_data() {
        let root = TempRoot::missing("thread-name");
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let (snapshots, snapshots_rx) = mpsc::channel();
        let (names, names_rx) = mpsc::channel();
        let events = spawn_data_thread(root.source(clock), move |snapshot| {
            let _ = names.send(thread::current().name().unwrap_or_default().to_string());
            let _ = snapshots.send(snapshot);
        })
        .expect("the data thread starts");

        next_snapshot(&snapshots_rx, Duration::from_secs(5));
        let name = names_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("a name arrives");
        assert_eq!(name, "data");
        drop(events);
    }

    fn five_hour_used(used_percent: f64) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent,
            window_minutes: 300,
            resets_at: utc("2026-11-25T11:00:00Z"),
        }
    }

    fn ring_used(snapshot: &IslandSnapshot) -> Option<f64> {
        snapshot.ring.as_ref().map(|ring| ring.used_percent)
    }

    #[test]
    fn a_limits_event_delivers_a_ring() {
        let root = TempRoot::new("loop-limits");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let (events, snapshots, handle) = spawn_loop(root.source(clock), loop_timings(50, 10_000));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(initial.ring, None);

        events
            .send(DataEvent::Limits(vec![five_hour_used(60.0)]))
            .unwrap();

        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(
            updated.ring,
            Some(LimitRing {
                kind: LimitKind::FiveHour,
                used_percent: 60.0,
            })
        );
        assert_eq!(updated.bars.len(), 1);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn two_limits_events_in_one_window_keep_only_the_last() {
        let root = TempRoot::new("loop-limits-batch");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let (events, snapshots, handle) = spawn_loop(root.source(clock), loop_timings(300, 10_000));
        next_snapshot(&snapshots, Duration::from_secs(2));

        events
            .send(DataEvent::Limits(vec![five_hour_used(60.0)]))
            .unwrap();
        events
            .send(DataEvent::Limits(vec![five_hour_used(70.0)]))
            .unwrap();

        let batched = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(ring_used(&batched).unwrap_or_default(), 70.0));
        expect_no_snapshot(&snapshots, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_file_event_and_a_limits_event_in_one_window_share_one_snapshot() {
        let root = TempRoot::new("loop-limits-with-file");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(300, 10_000));
        next_snapshot(&snapshots, Duration::from_secs(2));

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
        );
        events.send(changed(vec![file])).unwrap();
        events
            .send(DataEvent::Limits(vec![five_hour_used(60.0)]))
            .unwrap();

        let batched = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(batched.today_usd, 4.0), "{:?}", batched.today_usd);
        assert!(within(ring_used(&batched).unwrap_or_default(), 60.0));
        expect_no_snapshot(&snapshots, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }
}
