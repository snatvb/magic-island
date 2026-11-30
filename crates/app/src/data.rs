use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, TimeZone, Utc};

use agent_island_core::island::{IslandSnapshot, build_snapshot, week_start};
use agent_island_core::limits::LimitWindow;
use agent_island_core::pricing::PriceTable;
use agent_island_core::scan::cold_scan_paths;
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
}
