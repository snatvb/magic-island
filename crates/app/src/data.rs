use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_core::island::Memory;
use magic_island_core::ledger::{Ledger, LedgerDay};
use magic_island_core::limits::LimitWindow;
use magic_island_core::pricing::{ModelPrice, PriceTable};
use magic_island_core::scan::{cold_scan_paths, ingest_order};
use magic_island_core::session::{Provider, Session};
use magic_island_core::store::SessionStore;
use magic_island_core::usage::{UsagePeriod, UsageReport, usage_report};

mod backfill;
mod memory;
mod snapshot;
mod switches;
pub use switches::*;
mod event_loop;
mod opencode;
mod provisional;
mod t3;
mod watch;
pub use event_loop::*;
use opencode::*;
use t3::*;
pub use watch::*;

pub type Clock = Box<dyn Fn() -> DateTime<Utc> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanReport {
    pub files: usize,
    pub elapsed: Duration,
    pub opencode_sessions: Option<usize>,
}

type SessionKey = (Provider, String);

pub struct DataSource<Tz: TimeZone> {
    store: SessionStore,
    opencode: Option<OpenCodePart>,
    t3: Option<T3Part>,
    prices: PriceTable,
    limits: Vec<LimitWindow>,
    speed: SpeedWindowSwitches,
    clock: Clock,
    tz: Tz,
    ledger: Option<Ledger>,
    provisional: Option<Ledger>,
    ledger_path: Option<PathBuf>,
    memory_since: Option<DateTime<Utc>>,
    scan_whole: bool,
    failed_reads: HashSet<PathBuf>,
    backfill_running: bool,
    backfill_stale: bool,
    backfill_retry: Option<Instant>,
    ledger_warned: bool,
    backfill_tx: Option<Sender<Vec<(NaiveDate, LedgerDay)>>>,
    backfill_join: Option<std::thread::JoinHandle<()>>,
}

pub struct LedgerConfig {
    pub path: Option<PathBuf>,
    pub ledger: Ledger,
    pub memory_since: DateTime<Utc>,
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn new(store: SessionStore, prices: PriceTable, clock: Clock, tz: Tz) -> DataSource<Tz> {
        DataSource {
            store,
            opencode: None,
            t3: None,
            prices,
            limits: Vec::new(),
            speed: SpeedWindowSwitches::default(),
            clock,
            tz,
            ledger: None,
            provisional: None,
            ledger_path: None,
            memory_since: None,
            scan_whole: false,
            failed_reads: HashSet::new(),
            backfill_running: false,
            backfill_stale: false,
            backfill_retry: None,
            ledger_warned: false,
            backfill_tx: None,
            backfill_join: None,
        }
    }

    pub fn attach_backfill_tx(&mut self, tx: Sender<Vec<(NaiveDate, LedgerDay)>>) {
        self.backfill_tx = Some(tx);
    }

    pub fn with_speed_switches(self, speed: SpeedWindowSwitches) -> DataSource<Tz> {
        DataSource { speed, ..self }
    }

    pub fn speed_switches(&self) -> SpeedWindowSwitches {
        self.speed.clone()
    }

    pub fn root(&self) -> &Path {
        self.store.root()
    }

    pub fn cold_scan(&mut self) -> io::Result<ScanReport> {
        let started = Instant::now();
        let window = self.memory_window_start();
        self.read_opencode(OpencodeRead::Window(window));
        self.read_t3();
        let since = SystemTime::from(window);
        self.scan_whole = false;
        self.failed_reads.clear();
        let paths = match cold_scan_paths(self.store.root(), since) {
            Ok(paths) => paths,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        for path in &paths {
            let outcome = self.store.ingest(path);
            self.note_log_read(path, outcome);
        }
        let folder_returned = self.store.root().is_dir();
        let dropped = folder_returned
            && self
                .ledger
                .as_mut()
                .is_some_and(|ledger| ledger.drop_claude_absent());
        if dropped {
            self.save_ledger();
        }
        self.scan_whole = true;
        if self.ledger.is_some() {
            self.memory_since = Some(window);
        }
        Ok(ScanReport {
            files: paths.len(),
            elapsed: started.elapsed(),
            opencode_sessions: self
                .opencode
                .as_ref()
                .map(|part| part.store.sessions().count()),
        })
    }

    pub fn ingest_changed(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> usize {
        let ordered = ingest_order(self.store.root(), paths);
        let count = ordered.len();
        for path in ordered {
            let outcome = self.store.ingest(&path);
            self.note_log_read(&path, outcome);
        }
        count
    }

    pub fn set_limits(&mut self, limits: Vec<LimitWindow>) {
        self.limits = limits;
    }

    pub fn set_price_overrides(&mut self, overrides: BTreeMap<String, ModelPrice>) {
        let tiers_before = self.prices.tiers();
        self.prices.set_overrides(overrides);
        if self.prices.tiers() != tiers_before {
            self.recount_ledger();
        }
    }

    fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.store
            .sessions()
            .chain(self.opencode.iter().flat_map(|part| part.store.sessions()))
    }

    fn running_turns(&self, now: DateTime<Utc>) -> Vec<DateTime<Utc>> {
        self.sessions()
            .filter_map(|session| session.running_since(now))
            .collect()
    }

    fn session_keys(&self) -> HashSet<SessionKey> {
        self.sessions()
            .map(|session| (session.provider(), session.id().to_string()))
            .collect()
    }

    fn sessions_beyond(&self, known: &HashSet<SessionKey>) -> Vec<SessionKey> {
        self.sessions()
            .map(|session| (session.provider(), session.id().to_string()))
            .filter(|key| !known.contains(key))
            .collect()
    }

    pub fn usage_report(&self, period: UsagePeriod) -> UsageReport {
        let now = (self.clock)();
        let empty = Ledger::new(self.prices.tiers(), Vec::new());
        let ledger = self.ledger.as_ref().unwrap_or(&empty);
        let memory = Memory {
            since: self
                .memory_since
                .unwrap_or_else(|| self.memory_window_start()),
            whole: self.memory_whole(),
        };
        let dates = self.provisional_dates(ledger, memory, now);
        let mut report = usage_report(
            self.sessions(),
            &self.with_provisional_days(ledger, &dates),
            &self.prices,
            memory,
            period,
            now,
            &self.tz,
        );
        report.recounting = period != UsagePeriod::Hours24
            && report.points.first().is_some_and(|first| {
                let first = first.start_local.date();
                dates.iter().any(|date| *date >= first)
            });
        report.complete &= !report.recounting;
        report
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum DataEvent {
    FilesChanged(Vec<PathBuf>),
    OpenCodeChanged,
    Limits(Vec<LimitWindow>),
    Prices(BTreeMap<String, ModelPrice>),
    ViewChanged,
    UsageRequested(UsagePeriod),
}

pub fn cold_scan_message(root: &Path, result: &io::Result<ScanReport>) -> String {
    match result {
        Ok(report) => {
            let mut text = format!(
                "cold scan: {} files, {} ms",
                report.files,
                report.elapsed.as_millis()
            );
            if let Some(sessions) = report.opencode_sessions {
                let _ = write!(text, "; opencode: {sessions} sessions");
            }
            text
        }
        Err(error) => format!("logs folder not readable: {}: {error}", root.display()),
    }
}

#[cfg(test)]
mod tests;
