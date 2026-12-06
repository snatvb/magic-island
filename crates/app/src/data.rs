use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};
use notify::Watcher;

use magic_island_core::island::{IslandSnapshot, LEDGER_MONTH_DAYS, Memory, SessionLink};
use magic_island_core::ledger::{Ledger, LedgerDay, day_bounds};
use magic_island_core::limits::LimitWindow;
use magic_island_core::opencode::OpenCodeStore;
use magic_island_core::period::memory_floor;
use magic_island_core::pricing::{ModelPrice, PriceTable};
use magic_island_core::scan::{cold_scan_paths, ingest_order};
use magic_island_core::session::{Provider, Session};
use magic_island_core::settings::{IslandSpeedMode, SpeedWindow};
use magic_island_core::store::SessionStore;
use magic_island_core::usage::{UsagePeriod, UsageReport, usage_report};

use crate::opencode_source::{ChangeStamp, OpenCodeReader, change_stamp, is_opencode_change};
use crate::t3_source::read_links;

mod backfill;
mod memory;
mod snapshot;
mod switches;
pub use switches::*;

pub type Clock = Box<dyn Fn() -> DateTime<Utc> + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScanReport {
    pub files: usize,
    pub elapsed: Duration,
    pub opencode_sessions: Option<usize>,
}

struct OpenCodePart {
    db: PathBuf,
    store: OpenCodeStore,
    reader: Option<OpenCodeReader>,
    stamp: Option<ChangeStamp>,
    warned: bool,
    #[cfg(test)]
    reads: usize,
}

type SessionKey = (Provider, String);

struct T3Part {
    db: PathBuf,
    links: Vec<SessionLink>,
    unlinked: HashMap<SessionKey, Instant>,
    warned: bool,
}

impl T3Part {
    fn forget_linked(&mut self) {
        let links = &self.links;
        self.unlinked
            .retain(|key, _| !links.iter().any(|link| &link.child == key));
    }
}

enum OpencodeRead {
    Window(DateTime<Utc>),
    New,
}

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

    pub fn with_ledger(self, config: LedgerConfig) -> DataSource<Tz> {
        DataSource {
            ledger: Some(config.ledger),
            ledger_path: config.path,
            memory_since: Some(config.memory_since),
            ..self
        }
    }

    pub fn with_provisional_ledger(self, provisional: Ledger) -> DataSource<Tz> {
        let mut source = DataSource {
            provisional: Some(provisional),
            ..self
        };
        source.settle_provisional();
        source
    }

    fn month_dates(&self, now: DateTime<Utc>) -> (NaiveDate, NaiveDate) {
        let today = now.with_timezone(&self.tz).date_naive();
        let first = today - TimeDelta::days(LEDGER_MONTH_DAYS - 1);
        (first, today)
    }

    fn provisional_dates(
        &self,
        ledger: &Ledger,
        memory: Memory,
        now: DateTime<Utc>,
    ) -> Vec<NaiveDate> {
        let Some(provisional) = self.provisional.as_ref() else {
            return Vec::new();
        };
        let (first, today) = self.month_dates(now);
        ledger
            .missing(first, today, &self.tz)
            .into_iter()
            .filter(|date| provisional.contains_day(*date, &self.tz))
            .filter(|date| !memory.whole || day_bounds(*date, &self.tz).0 < memory.since)
            .collect()
    }

    fn with_provisional_days<'a>(
        &self,
        ledger: &'a Ledger,
        dates: &[NaiveDate],
    ) -> Cow<'a, Ledger> {
        let Some(provisional) = self.provisional.as_ref().filter(|_| !dates.is_empty()) else {
            return Cow::Borrowed(ledger);
        };
        let mut merged = ledger.clone();
        for date in dates {
            if let Some(day) = provisional.stored_day(*date, &self.tz) {
                merged.insert(*date, day.clone());
            }
        }
        Cow::Owned(merged)
    }

    pub fn with_opencode(self, db: PathBuf) -> DataSource<Tz> {
        DataSource {
            opencode: Some(OpenCodePart {
                db,
                store: OpenCodeStore::default(),
                reader: None,
                stamp: None,
                warned: false,
                #[cfg(test)]
                reads: 0,
            }),
            ..self
        }
    }

    pub fn with_t3(self, db: PathBuf) -> DataSource<Tz> {
        DataSource {
            t3: Some(T3Part {
                db,
                links: Vec::new(),
                unlinked: HashMap::new(),
                warned: false,
            }),
            ..self
        }
    }

    fn read_t3(&mut self) {
        let floor = memory_floor((self.clock)(), &self.tz);
        let Some(part) = self.t3.as_mut() else {
            return;
        };
        if !part.db.is_file() {
            part.links.clear();
            return;
        }
        match read_links(&part.db, floor) {
            Ok(links) => {
                part.links = links;
                part.forget_linked();
                part.warned = false;
            }
            Err(error) => {
                part.unlinked.clear();
                if !part.warned {
                    log_line!("t3: {error}");
                    part.warned = true;
                }
            }
        }
    }

    pub fn root(&self) -> &Path {
        self.store.root()
    }

    pub fn opencode_db(&self) -> Option<&Path> {
        self.opencode.as_ref().map(|part| part.db.as_path())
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

    fn read_opencode(&mut self, mode: OpencodeRead) {
        let window = self.memory_window_start();
        let keep_from = self.memory_since.unwrap_or(window);
        let Some(part) = self.opencode.as_mut() else {
            return;
        };
        if part.reader.is_none() {
            if !part.db.is_file() {
                return;
            }
            part.reader = Some(OpenCodeReader::new(part.db.clone(), window));
        }
        let reader = part.reader.as_mut().expect("the reader was just created");
        let stamp = change_stamp(&part.db);
        #[cfg(test)]
        {
            part.reads += 1;
        }
        let outcome = match mode {
            OpencodeRead::Window(window_start) => reader.read_since(window_start),
            OpencodeRead::New => reader.read_new(),
        };
        match outcome {
            Ok(rows) => {
                part.stamp = stamp;
                part.warned = false;
                if matches!(mode, OpencodeRead::Window(_)) {
                    part.store.clear();
                }
                for row in rows.sessions {
                    part.store.apply_session(row);
                }
                for answer in rows
                    .answers
                    .into_iter()
                    .filter(|answer| answer.at >= keep_from)
                {
                    part.store.apply_answer(answer);
                }
            }
            Err(error) => warn_once(part, &error.to_string()),
        }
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

    fn has_running_opencode_session(&self) -> bool {
        let now = (self.clock)();
        self.opencode
            .iter()
            .flat_map(|part| part.store.sessions())
            .any(|session| session.running_since(now).is_some())
    }

    fn opencode_unchanged(&self) -> bool {
        self.opencode.as_ref().is_some_and(|part| {
            let current = change_stamp(&part.db);
            current.is_some() && part.stamp == current
        })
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

    fn awaits_links(&mut self, fresh: Vec<SessionKey>, now: Instant, wait: Duration) -> bool {
        let Some(part) = self.t3.as_mut() else {
            return false;
        };
        part.unlinked
            .extend(fresh.into_iter().map(|key| (key, now)));
        part.unlinked
            .retain(|_, appeared| now.duration_since(*appeared) < wait);
        !part.unlinked.is_empty()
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

fn warn_once(part: &mut OpenCodePart, error: &str) {
    if !part.warned {
        log_line!("opencode: {error}");
        part.warned = true;
    }
}

const BACKFILL_POLL: Duration = Duration::from_millis(100);
const SPEED_REBUILD: Duration = Duration::from_secs(5);

fn speed_rebuild_interval(island_window: SpeedWindow) -> Duration {
    SPEED_REBUILD.min(Duration::from_secs_f64(
        island_window.seconds() as f64 / 2.0,
    ))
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopTimings {
    pub batch: Duration,
    pub idle_rebuild: Duration,
    pub link_wait: Duration,
    pub opencode_poll: Duration,
}

impl Default for LoopTimings {
    fn default() -> LoopTimings {
        LoopTimings {
            batch: Duration::from_millis(250),
            idle_rebuild: Duration::from_secs(30),
            link_wait: Duration::from_secs(30),
            opencode_poll: Duration::from_secs(2),
        }
    }
}

pub fn changed_logs(event: &notify::Event) -> Vec<PathBuf> {
    match event.kind {
        notify::EventKind::Create(_) | notify::EventKind::Modify(_) => event
            .paths
            .iter()
            .filter(|path| {
                path.extension() == Some(OsStr::new("jsonl"))
                    || path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().ends_with(".meta.json"))
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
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

fn remember_prices(latest: &mut Option<BTreeMap<String, ModelPrice>>, event: &DataEvent) {
    if let DataEvent::Prices(overrides) = event {
        *latest = Some(overrides.clone());
    }
}

fn remember_opencode(seen: &mut bool, event: &DataEvent) {
    if matches!(event, DataEvent::OpenCodeChanged) {
        *seen = true;
    }
}

fn remember_usage(latest: &mut Option<UsagePeriod>, event: &DataEvent) {
    if let DataEvent::UsageRequested(period) = event {
        *latest = Some(*period);
    }
}

fn drain_backfill(rx: &Receiver<Vec<(NaiveDate, LedgerDay)>>) -> Vec<(NaiveDate, LedgerDay)> {
    let mut days = Vec::new();
    while let Ok(batch) = rx.try_recv() {
        days.extend(batch);
    }
    days
}

fn redeliver_incomplete_usage<Tz: TimeZone>(
    source: &mut DataSource<Tz>,
    pending: &mut Option<UsagePeriod>,
    on_usage: &mut impl FnMut(UsageReport),
) {
    let Some(period) = *pending else {
        return;
    };
    let report = source.usage_report(period);
    if report.complete {
        *pending = None;
    }
    on_usage(report);
}

fn maintenance_if_due<Tz>(
    source: &mut DataSource<Tz>,
    on_maintenance: &mut impl FnMut(&mut DataSource<Tz>),
    last_maintenance: &mut Instant,
    timings: LoopTimings,
) -> bool
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    if last_maintenance.elapsed() < timings.idle_rebuild {
        return false;
    }
    source.maintain_ledger();
    source.read_opencode(OpencodeRead::New);
    source.read_t3();
    on_maintenance(source);
    source.start_ledger_backfill();
    *last_maintenance = Instant::now();
    true
}

fn anything_running<Tz: TimeZone>(published: &IslandSnapshot, source: &DataSource<Tz>) -> bool {
    published.rows.iter().any(|row| row.running_since.is_some())
        || source.has_running_opencode_session()
}

fn poll_opencode<Tz: TimeZone>(source: &mut DataSource<Tz>, timings: LoopTimings) -> bool {
    let opencode_changed = !source.opencode_unchanged();
    let fresh = if opencode_changed {
        let known = source.session_keys();
        source.read_opencode(OpencodeRead::New);
        source.sessions_beyond(&known)
    } else {
        Vec::new()
    };
    let relink = source.awaits_links(fresh, Instant::now(), timings.link_wait);
    if relink {
        source.read_t3();
    }
    opencode_changed || relink
}

pub fn run_loop<Tz>(
    mut source: DataSource<Tz>,
    events: Receiver<DataEvent>,
    timings: LoopTimings,
    mut on_maintenance: impl FnMut(&mut DataSource<Tz>),
    mut on_snapshot: impl FnMut(IslandSnapshot),
    mut on_usage: impl FnMut(UsageReport),
) where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let mut last = source.snapshot();
    on_snapshot(last.clone());
    let mut last_maintenance = Instant::now();
    let mut last_opencode_read = Instant::now();
    let (backfill_tx, backfill_rx) = mpsc::channel();
    source.attach_backfill_tx(backfill_tx);
    source.start_ledger_backfill();
    let mut pending_usage: Option<UsagePeriod> = None;
    loop {
        let polling =
            source.opencode_db().is_some_and(|db| db.is_file()) && anything_running(&last, &source);
        let base = if polling {
            timings.idle_rebuild.min(
                timings
                    .opencode_poll
                    .saturating_sub(last_opencode_read.elapsed()),
            )
        } else {
            timings.idle_rebuild
        };
        let mode = source.speed.mode();
        let speed_shown = source.speed.shown()
            && match mode {
                IslandSpeedMode::Throughput => last.live_tokens_per_second.is_some(),
                IslandSpeedMode::Combined => last.combined.is_some(),
            };
        let timeout = if source.backfill_running {
            base.min(BACKFILL_POLL)
        } else {
            base
        };
        let timeout = if speed_shown {
            timeout.min(speed_rebuild_interval(source.speed.island()))
        } else {
            timeout
        };
        let first = match events.recv_timeout(timeout) {
            Ok(event) => event,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let maintained = maintenance_if_due(
                    &mut source,
                    &mut on_maintenance,
                    &mut last_maintenance,
                    timings,
                );
                let read = if maintained {
                    last_opencode_read = Instant::now();
                    true
                } else if polling && last_opencode_read.elapsed() >= timings.opencode_poll {
                    let polled = poll_opencode(&mut source, timings);
                    last_opencode_read = Instant::now();
                    polled
                } else {
                    false
                };
                let backfilled = drain_backfill(&backfill_rx);
                let had_backfill = !backfilled.is_empty();
                let days_added = had_backfill && source.finish_ledger_backfill(backfilled);
                let died = !had_backfill && source.note_backfill_stopped();
                if read || had_backfill || died || speed_shown {
                    let snapshot = source.snapshot();
                    if snapshot != last {
                        on_snapshot(snapshot.clone());
                        last = snapshot;
                    }
                }
                if days_added {
                    redeliver_incomplete_usage(&mut source, &mut pending_usage, &mut on_usage);
                }
                continue;
            }
        };
        let started = Instant::now();
        let deadline = started + timings.batch;
        let mut paths: BTreeSet<PathBuf> = BTreeSet::new();
        let mut latest_limits: Option<Vec<LimitWindow>> = None;
        let mut latest_prices: Option<BTreeMap<String, ModelPrice>> = None;
        let mut opencode_changed = false;
        let mut usage_request: Option<UsagePeriod> = None;
        add_event_paths(&mut paths, &first);
        remember_limits(&mut latest_limits, &first);
        remember_prices(&mut latest_prices, &first);
        remember_opencode(&mut opencode_changed, &first);
        remember_usage(&mut usage_request, &first);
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
                    remember_prices(&mut latest_prices, &event);
                    remember_opencode(&mut opencode_changed, &event);
                    remember_usage(&mut usage_request, &event);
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
        if let Some(overrides) = latest_prices {
            source.set_price_overrides(overrides);
            source.start_ledger_backfill();
        }
        let backfilled = drain_backfill(&backfill_rx);
        let days_added = !backfilled.is_empty() && source.finish_ledger_backfill(backfilled);
        let known = source.session_keys();
        let count = source.ingest_changed(paths);
        if opencode_changed {
            source.read_opencode(OpencodeRead::New);
            last_opencode_read = Instant::now();
        }
        let fresh = source.sessions_beyond(&known);
        let relink = source.awaits_links(fresh, Instant::now(), timings.link_wait);
        let maintained = maintenance_if_due(
            &mut source,
            &mut on_maintenance,
            &mut last_maintenance,
            timings,
        );
        if relink && !maintained {
            source.read_t3();
        }
        if maintained {
            last_opencode_read = Instant::now();
        }
        if let Some(period) = usage_request {
            let report = source.usage_report(period);
            pending_usage = if report.complete { None } else { Some(period) };
            on_usage(report);
        } else if days_added {
            redeliver_incomplete_usage(&mut source, &mut pending_usage, &mut on_usage);
        }
        let snapshot = source.snapshot();
        log_line!("{}", update_message(count, started.elapsed()));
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
            log_line!("watching logs failed: {}: {error}", root.display());
            None
        }
    }
}

fn folder_birth(root: &Path) -> Option<SystemTime> {
    root.metadata()
        .ok()
        .and_then(|metadata| metadata.created().ok())
}

struct LogsWatch {
    root: PathBuf,
    sender: Sender<DataEvent>,
    watcher: Option<notify::RecommendedWatcher>,
    birth: Option<SystemTime>,
    opencode_db: Option<PathBuf>,
    opencode_watcher: Option<notify::RecommendedWatcher>,
}

fn attach_opencode_watcher(
    db: &Path,
    events: Sender<DataEvent>,
) -> Option<notify::RecommendedWatcher> {
    let folder = db.parent()?;
    let watch = db.to_path_buf();
    let outcome = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        if let Ok(event) = result
            && is_opencode_change(&event, &watch)
        {
            let _ = events.send(DataEvent::OpenCodeChanged);
        }
    })
    .and_then(|mut watcher| {
        watcher
            .watch(folder, notify::RecursiveMode::NonRecursive)
            .map(|()| watcher)
    });
    match outcome {
        Ok(watcher) => Some(watcher),
        Err(error) => {
            log_line!("watching opencode db failed: {}: {error}", db.display());
            None
        }
    }
}

impl LogsWatch {
    fn new(root: PathBuf, opencode_db: Option<PathBuf>, sender: Sender<DataEvent>) -> LogsWatch {
        let watcher = attach_watcher(&root, sender.clone());
        let birth = watcher.as_ref().and_then(|_| folder_birth(&root));
        let opencode_watcher = opencode_db
            .as_deref()
            .and_then(|db| attach_opencode_watcher(db, sender.clone()));
        LogsWatch {
            root,
            sender,
            watcher,
            birth,
            opencode_db,
            opencode_watcher,
        }
    }

    fn gone(&self) -> bool {
        match folder_birth(&self.root) {
            Some(now) => Some(now) != self.birth,
            None => !self.root.is_dir(),
        }
    }

    fn refresh<Tz: TimeZone>(&mut self, source: &mut DataSource<Tz>) {
        if self.watcher.is_some() && self.gone() {
            log_line!("logs folder gone: {}", self.root.display());
            self.watcher = None;
            self.birth = None;
        }
        if self.watcher.is_none() && self.root.is_dir() {
            self.watcher = attach_watcher(&self.root, self.sender.clone());
            self.birth = self.watcher.as_ref().and_then(|_| folder_birth(&self.root));
            if self.watcher.is_some() {
                log_line!("{}", cold_scan_message(&self.root, &source.cold_scan()));
            }
        }
        self.refresh_opencode();
    }

    fn refresh_opencode(&mut self) {
        if self.opencode_watcher.is_some() {
            return;
        }
        let Some(db) = self.opencode_db.as_deref() else {
            return;
        };
        if !db.parent().is_some_and(|folder| folder.is_dir()) {
            return;
        }
        self.opencode_watcher = attach_opencode_watcher(db, self.sender.clone());
    }
}

fn run_data_thread<Tz>(
    mut source: DataSource<Tz>,
    events: Receiver<DataEvent>,
    watcher_events: Sender<DataEvent>,
    timings: LoopTimings,
    on_snapshot: impl FnMut(IslandSnapshot),
    on_usage: impl FnMut(UsageReport),
) where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let root = source.root().to_path_buf();
    let opencode_db = source.opencode_db().map(PathBuf::from);
    let mut watch = LogsWatch::new(root.clone(), opencode_db, watcher_events);
    log_line!("{}", cold_scan_message(&root, &source.cold_scan()));
    run_loop(
        source,
        events,
        timings,
        move |source| watch.refresh(source),
        on_snapshot,
        on_usage,
    );
}

pub fn spawn_data_thread_with<Tz>(
    source: DataSource<Tz>,
    timings: LoopTimings,
    on_snapshot: impl FnMut(IslandSnapshot) + Send + 'static,
    on_usage: impl FnMut(UsageReport) + Send + 'static,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let (sender, receiver) = mpsc::channel();
    let watcher_events = sender.clone();
    std::thread::Builder::new()
        .name("data".to_string())
        .spawn(move || {
            run_data_thread(
                source,
                receiver,
                watcher_events,
                timings,
                on_snapshot,
                on_usage,
            );
        })?;
    Ok(sender)
}

pub fn spawn_data_thread<Tz>(
    source: DataSource<Tz>,
    on_snapshot: impl FnMut(IslandSnapshot) + Send + 'static,
    on_usage: impl FnMut(UsageReport) + Send + 'static,
) -> io::Result<Sender<DataEvent>>
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    spawn_data_thread_with(source, LoopTimings::default(), on_snapshot, on_usage)
}

#[cfg(test)]
mod tests;
