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

use magic_island_core::island::{
    IslandSnapshot, LEDGER_MONTH_DAYS, Memory, SessionLink, build_snapshot, fill_month, week_start,
};
use magic_island_core::ledger::{Ledger, LedgerDay, day_bounds};
use magic_island_core::limits::LimitWindow;
use magic_island_core::opencode::OpenCodeStore;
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
    Week(DateTime<Utc>),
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
        let week = week_start((self.clock)(), &self.tz);
        let Some(part) = self.t3.as_mut() else {
            return;
        };
        if !part.db.is_file() {
            part.links.clear();
            return;
        }
        match read_links(&part.db, week) {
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
        self.read_opencode(OpencodeRead::Week(window));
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
            OpencodeRead::Week(week_start) => reader.read_week(week_start),
            OpencodeRead::New => reader.read_new(),
        };
        match outcome {
            Ok(rows) => {
                part.stamp = stamp;
                part.warned = false;
                if matches!(mode, OpencodeRead::Week(_)) {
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

    pub fn snapshot(&self) -> IslandSnapshot {
        let sessions = self.sessions();
        let links = self.t3.as_ref().map_or(&[][..], |part| &part.links);
        let now = (self.clock)();
        let mut snapshot = build_snapshot(
            sessions,
            links,
            &self.prices,
            &self.limits,
            now,
            &self.tz,
            self.speed.windows(),
        );
        if let Some(ledger) = self.ledger.as_ref() {
            let memory = Memory {
                since: self
                    .memory_since
                    .unwrap_or_else(|| week_start(now, &self.tz)),
                whole: self.memory_whole(),
            };
            let dates = self.provisional_dates(ledger, memory, now);
            fill_month(
                &mut snapshot,
                self.sessions(),
                &self.with_provisional_days(ledger, &dates),
                &self.prices,
                memory,
                now,
                &self.tz,
            );
        }
        snapshot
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
    SpeedChanged,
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
mod tests {
    use super::*;
    use crate::dump::render_snapshot;
    use chrono::Days;
    use magic_island_core::island::{Collapsed, LimitRings};
    use magic_island_core::limits::LimitKind;
    use magic_island_core::session::Provider;
    use magic_island_core::settings::Choice;
    use magic_island_core::settings::{LimitRingMode, OuterRing};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::time::UNIX_EPOCH;

    pub(super) struct TempRoot {
        pub(super) path: PathBuf,
    }

    impl TempRoot {
        pub(super) fn new(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("magic-island-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempRoot { path }
        }

        pub(super) fn missing(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("magic-island-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            TempRoot { path }
        }

        pub(super) fn write(&self, relative: &str, content: &str, modified: Option<SystemTime>) {
            let path = self.path.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, format!("{content}\n")).unwrap();
            if let Some(modified) = modified {
                let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
                file.set_modified(modified).unwrap();
            }
        }

        pub(super) fn source(&self, clock: Clock) -> DataSource<Utc> {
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

    pub(super) fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    pub(super) fn epoch(instant: &str) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(utc(instant).timestamp() as u64)
    }

    pub(super) fn movable_clock(initial: DateTime<Utc>) -> (Arc<AtomicI64>, Clock) {
        let seconds = Arc::new(AtomicI64::new(initial.timestamp()));
        let shared = Arc::clone(&seconds);
        let clock: Clock = Box::new(move || {
            DateTime::from_timestamp(shared.load(Ordering::SeqCst), 0)
                .expect("test timestamps are inside the chrono range")
        });
        (seconds, clock)
    }

    pub(super) fn prompt(seconds: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{seconds}","message":{{"role":"user","content":"Go"}}}}"#
        )
    }

    pub(super) fn assistant(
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

    pub(super) fn opus_line(seconds: &str, message_id: &str, stop_reason: &str) -> String {
        assistant(
            seconds,
            message_id,
            "claude-opus-5-5",
            stop_reason,
            1_000_000,
            0,
        )
    }

    pub(super) fn within(actual: f64, expected: f64) -> bool {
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
        let five_hour = snapshot.rings.five_hour.as_ref().expect("five hour ring");
        assert_eq!(five_hour.kind, LimitKind::FiveHour);
        assert_eq!(five_hour.used_percent, 60.0);
        assert!(
            (five_hour.time_left_percent - 20.0).abs() < 1e-6,
            "{:?}",
            five_hour.time_left_percent
        );
        let fuller = snapshot.rings.fuller.as_ref().expect("fuller ring");
        assert_eq!(fuller.kind, LimitKind::FiveHour);
        assert_eq!(fuller.used_percent, 60.0);
        assert!(
            (fuller.time_left_percent - 20.0).abs() < 1e-6,
            "{:?}",
            fuller.time_left_percent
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
        assert_eq!(snapshot.rings, LimitRings::default());
    }

    #[test]
    fn a_missing_root_scans_as_no_claude_sessions() {
        let root = TempRoot::missing("no-root");
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock);

        let report = source
            .cold_scan()
            .expect("a logs folder that was never there means no Claude");
        assert_eq!(report.files, 0);
        let snapshot = source.snapshot();
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        assert!(snapshot.rows.is_empty());
        assert!(
            render_snapshot(
                &snapshot,
                LimitRingMode::Both,
                OuterRing::FiveHour,
                SpeedWindow::M1,
            )
            .starts_with("collapsed idle today=$0.00\n")
        );
    }

    use std::thread;

    use notify::event::{AccessKind, CreateKind, DataChange, ModifyKind, RemoveKind, RenameMode};

    fn loop_timings(batch: u64, idle_rebuild: u64) -> LoopTimings {
        LoopTimings {
            batch: Duration::from_millis(batch),
            idle_rebuild: Duration::from_millis(idle_rebuild),
            ..LoopTimings::default()
        }
    }

    fn poll_timings(poll: u64) -> LoopTimings {
        LoopTimings {
            batch: Duration::from_millis(20),
            idle_rebuild: Duration::from_millis(10_000),
            opencode_poll: Duration::from_millis(poll),
            ..LoopTimings::default()
        }
    }

    pub(super) fn spawn_loop(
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
            run_loop(
                source,
                receiver,
                timings,
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
            );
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

    pub(super) fn append_line(path: &Path, line: &str) {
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
        let events = spawn_data_thread(
            root.source(clock),
            move |snapshot| {
                let _ = snapshots.send(snapshot);
            },
            |_| {},
        )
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
    fn a_content_change_keeps_a_subagent_meta_path() {
        let event = notify_event(
            notify::EventKind::Modify(ModifyKind::Data(DataChange::Content)),
            &["p/s1/subagents/agent-a1.meta.json", "notes.txt"],
        );
        assert_eq!(
            changed_logs(&event),
            [PathBuf::from("p/s1/subagents/agent-a1.meta.json")]
        );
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
            opencode_sessions: None,
        });
        assert_eq!(
            cold_scan_message(Path::new("R"), &report),
            "cold scan: 6 files, 1500 ms"
        );
    }

    #[test]
    fn a_cold_scan_message_names_the_opencode_session_count() {
        let report: io::Result<ScanReport> = Ok(ScanReport {
            files: 6,
            elapsed: Duration::from_millis(1500),
            opencode_sessions: Some(3),
        });
        assert_eq!(
            cold_scan_message(Path::new("R"), &report),
            "cold scan: 6 files, 1500 ms; opencode: 3 sessions"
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
            started.elapsed() < Duration::from_secs(5),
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
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(1_000, 10_000));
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
        thread::sleep(Duration::from_millis(600));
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
    fn a_running_session_takes_the_island_speed_out_within_five_seconds_of_its_minute() {
        let root = TempRoot::new("loop-speed-fade");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:25Z"));
        let speed = SpeedWindowSwitches::default();
        speed.set_shown(true);
        let mut source = root.source(clock).with_speed_switches(speed);
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(first.live_tokens_per_second, Some(20.0));

        seconds.store(utc("2026-12-04T12:01:21Z").timestamp(), Ordering::SeqCst);
        let started = Instant::now();
        let faded = next_snapshot(&snapshots, Duration::from_secs(12));
        let waited = started.elapsed();
        assert_eq!(faded.live_tokens_per_second, None);
        assert!(
            waited < Duration::from_secs(6),
            "the speed sat on the island {waited:?} after its minute ran out: while a live \
             speed is published the loop must wake at least every five seconds"
        );
        expect_no_snapshot(&snapshots, Duration::from_secs(6));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_fifteen_second_island_window_takes_the_speed_out_within_twenty_seconds_of_the_output() {
        let root = TempRoot::new("loop-speed-15s");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:25Z"));
        let speed = SpeedWindowSwitches::new(SpeedWindow::S15, SpeedWindow::M5);
        speed.set_shown(true);
        let mut source = root.source(clock).with_speed_switches(speed);
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(
            first.live_tokens_per_second,
            Some(40.0),
            "a 15 s window holds 10 of the answer's 20 s: 600 of its 1 200 tokens over 15 s"
        );

        seconds.store(utc("2026-12-04T12:00:40Z").timestamp(), Ordering::SeqCst);
        let started = Instant::now();
        let faded = next_snapshot(&snapshots, Duration::from_secs(12));
        let waited = started.elapsed();
        assert_eq!(
            faded.live_tokens_per_second, None,
            "20 s after the last answer a 15 s window has nothing left to show"
        );
        assert!(
            waited < Duration::from_secs(6),
            "the speed sat on the island {waited:?} after its 15 s window ran out: while a live \
             speed is published the loop must wake at least every five seconds"
        );
        expect_no_snapshot(&snapshots, Duration::from_secs(6));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_five_second_island_window_takes_the_speed_out_within_eight_seconds_of_the_output() {
        let root = TempRoot::new("loop-speed-5s");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:22Z"));
        let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5);
        speed.set_shown(true);
        let mut source = root.source(clock).with_speed_switches(speed);
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(
            first.live_tokens_per_second,
            Some(36.0),
            "a 5 s window holds 3 of the answer's 20 s: 180 of its 1 200 tokens over 5 s"
        );

        seconds.store(utc("2026-12-04T12:00:26Z").timestamp(), Ordering::SeqCst);
        let started = Instant::now();
        let faded = next_snapshot(&snapshots, Duration::from_secs(9));
        let waited = started.elapsed();
        assert_eq!(
            faded.live_tokens_per_second, None,
            "6 s after the last answer a 5 s window has nothing left to show"
        );
        assert!(
            waited < Duration::from_secs(4),
            "the speed sat on the island {waited:?} after its 5 s window ran out: while a live \
             speed is published the loop must wake at least every half window"
        );
        expect_no_snapshot(&snapshots, Duration::from_secs(6));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_fifteen_second_island_window_wakes_the_loop_and_combined_keeps_the_run_speed() {
        let root = TempRoot::new("loop-combined-15s");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:26Z"));
        let speed = SpeedWindowSwitches::new(SpeedWindow::S15, SpeedWindow::M5);
        speed.set_shown(true);
        speed.set_mode(IslandSpeedMode::Combined);
        let mut source = root.source(clock).with_speed_switches(speed);
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(
            first.combined,
            Some(60.0),
            "the island window must keep the combined speed while the answer is inside it"
        );
        assert_eq!(first.rows[0].tokens_per_second, Some(60.0));

        seconds.store(utc("2026-12-04T12:00:36Z").timestamp(), Ordering::SeqCst);
        let started = Instant::now();
        let faded = next_snapshot(&snapshots, Duration::from_secs(12));
        let waited = started.elapsed();
        assert_eq!(
            faded.combined,
            Some(60.0),
            "16 s after the answer the agent still runs, so Combined keeps its speed since it started"
        );
        assert_eq!(
            faded.rows[0].tokens_per_second,
            Some(60.0),
            "the row window must keep the row speed after the island window has faded"
        );
        assert!(
            waited < Duration::from_secs(6),
            "the next snapshot came {waited:?} after the island window ran out: while a speed is \
             published the loop must wake at the island-window pace"
        );
        expect_no_snapshot(&snapshots, Duration::from_secs(6));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_five_second_island_window_takes_the_throughput_out_and_combined_keeps_the_run_speed() {
        let root = TempRoot::new("loop-combined-5s");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:22Z"));
        let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5);
        speed.set_shown(true);
        speed.set_mode(IslandSpeedMode::Combined);
        let mut source = root.source(clock).with_speed_switches(speed);
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(first.combined, Some(60.0));
        assert_eq!(first.live_tokens_per_second, Some(36.0));

        seconds.store(utc("2026-12-04T12:00:26Z").timestamp(), Ordering::SeqCst);
        let started = Instant::now();
        let faded = next_snapshot(&snapshots, Duration::from_secs(12));
        let waited = started.elapsed();
        assert_eq!(
            faded.combined,
            Some(60.0),
            "6 s after the answer the agent still runs, so Combined keeps its speed since it started"
        );
        assert_eq!(
            faded.live_tokens_per_second, None,
            "the throughput fades with the island window"
        );
        assert_eq!(
            faded.rows[0].tokens_per_second,
            Some(60.0),
            "only the row window may keep a row speed, and it does"
        );
        assert!(
            waited < Duration::from_secs(4),
            "the throughput sat on the island {waited:?} after its 5 s island window ran out: \
             the loop must wake at half the island window"
        );
        expect_no_snapshot(&snapshots, Duration::from_secs(6));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_speed_window_change_wakes_the_loop_before_the_idle_rebuild() {
        let root = TempRoot::new("loop-speed-wake");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (_, clock) = movable_clock(utc("2026-12-04T12:00:40Z"));
        let speed = SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5);
        speed.set_shown(true);
        let mut source = root.source(clock).with_speed_switches(speed.clone());
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(first.live_tokens_per_second, None);

        speed.set_island(SpeedWindow::M1);
        events.send(DataEvent::SpeedChanged).unwrap();
        let started = Instant::now();
        let lit = next_snapshot(&snapshots, Duration::from_secs(12));
        let waited = started.elapsed();
        assert!(
            waited < Duration::from_secs(6),
            "the panel change reached the island only after {waited:?}: a settings change \
             must wake the loop instead of waiting for the idle rebuild"
        );
        assert_eq!(
            lit.live_tokens_per_second,
            Some(20.0),
            "a 60 s window over the answer 20 s old must read 1 200 tokens as 20 t/s"
        );
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_speed_switch_off_gives_the_loop_no_speed_wakeups() {
        let root = TempRoot::new("loop-speed-off");
        let content = format!(
            "{}\n{}",
            prompt("2026-12-04T12:00:00.000Z"),
            assistant(
                "2026-12-04T12:00:20.000Z",
                "msg_live",
                "claude-opus-5-5",
                "tool_use",
                10,
                1_200,
            )
        );
        root.write("p/live.jsonl", &content, None);
        let (seconds, clock) = movable_clock(utc("2026-12-04T12:00:22Z"));
        let mut source = root
            .source(clock)
            .with_speed_switches(SpeedWindowSwitches::new(SpeedWindow::S5, SpeedWindow::M5));
        source.cold_scan().expect("the cold scan");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 10_000));

        let first = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(first.live_tokens_per_second, Some(36.0));

        seconds.store(utc("2026-12-04T12:00:26Z").timestamp(), Ordering::SeqCst);
        expect_no_snapshot(&snapshots, Duration::from_secs(6));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_five_second_window_rebuilds_the_live_speed_every_two_and_a_half_seconds() {
        assert_eq!(
            speed_rebuild_interval(SpeedWindow::S5),
            Duration::from_millis(2_500)
        );
    }

    #[test]
    fn every_window_from_fifteen_seconds_keeps_the_live_speed_rebuild_every_five_seconds() {
        for window in [
            SpeedWindow::S15,
            SpeedWindow::S30,
            SpeedWindow::M1,
            SpeedWindow::M2,
            SpeedWindow::M5,
        ] {
            assert_eq!(
                speed_rebuild_interval(window),
                Duration::from_secs(5),
                "{}",
                window.word()
            );
        }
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
        let events = spawn_data_thread(
            root.source(clock),
            move |snapshot| {
                let _ = names.send(thread::current().name().unwrap_or_default().to_string());
                let _ = snapshots.send(snapshot);
            },
            |_| {},
        )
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
        snapshot.rings.fuller.as_ref().map(|ring| ring.used_percent)
    }

    #[test]
    fn a_limits_event_delivers_a_ring() {
        let root = TempRoot::new("loop-limits");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let (events, snapshots, handle) = spawn_loop(root.source(clock), loop_timings(50, 10_000));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(initial.rings, LimitRings::default());

        events
            .send(DataEvent::Limits(vec![five_hour_used(60.0)]))
            .unwrap();

        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        let fuller = updated.rings.fuller.as_ref().expect("fuller ring");
        assert_eq!(fuller.kind, LimitKind::FiveHour);
        assert_eq!(fuller.used_percent, 60.0);
        assert!(
            (fuller.time_left_percent - 20.0).abs() < 1e-6,
            "{:?}",
            fuller.time_left_percent
        );
        assert_eq!(updated.rings.week, None);
        assert_eq!(updated.bars.len(), 1);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn two_limits_events_in_one_window_keep_only_the_last() {
        let root = TempRoot::new("loop-limits-batch");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let (events, snapshots, handle) = spawn_loop(root.source(clock), loop_timings(600, 10_000));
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
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(600, 10_000));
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

    fn usage_fixture_root(name: &str) -> (TempRoot, Clock) {
        let root = TempRoot::new(name);
        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T06:05:00.000Z"),
            opus_line("2026-11-25T06:06:00.000Z", "msg_a", "end_turn")
        );
        root.write("p/a.jsonl", &content, None);
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        (root, clock)
    }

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
        let handle = thread::spawn(move || {
            run_loop(
                root.source(clock),
                receiver,
                loop_timings(20, 10_000),
                |_| {},
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
            )
        });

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
        let handle = thread::spawn(move || {
            run_loop(
                root.source(clock),
                receiver,
                loop_timings(20, 10_000),
                |_| {},
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
            )
        });

        let report = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("a report arrives");
        assert_eq!(report.period, UsagePeriod::Days30);
        assert_eq!(report.points.len(), 30);
        assert!(
            reports_rx.recv_timeout(Duration::from_millis(500)).is_err(),
            "only the latest period must be answered"
        );
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    fn spawn_usage_loop(
        source: DataSource<Utc>,
    ) -> (
        Sender<DataEvent>,
        Receiver<UsageReport>,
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
                loop_timings(0, 10_000),
                |_| {},
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                move |report| {
                    let _ = reports.send(report);
                },
            )
        });
        (events, reports_rx, snapshots_rx, handle)
    }

    fn expect_no_report(rx: &Receiver<UsageReport>, wait: Duration) {
        match rx.recv_timeout(wait) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(report) => panic!("expected no report, got {report:?}"),
            Err(RecvTimeoutError::Disconnected) => {
                panic!("expected no report, the loop returned")
            }
        }
    }

    fn month_backfill_source(name: &str, skip: NaiveDate) -> (TempRoot, DataSource<Utc>) {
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
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        (root, source)
    }

    #[test]
    fn an_incomplete_usage_report_is_recomputed_when_the_backfill_lands() {
        let (_root, source) = month_backfill_source("usage-backfill-follow", far_day());
        let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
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

        let second = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the stored day brings a second report");
        assert_eq!(second.period, UsagePeriod::Days30);
        assert!(second.complete, "the stored day completes the period");
        assert!(second.points.iter().all(|point| point.providers.is_some()));
        assert!(second.usd > first.usd, "{} vs {}", second.usd, first.usd);
        assert!(within(second.usd, 4.0), "{}", second.usd);
        expect_no_report(&reports_rx, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_backfill_landing_between_file_events_redelivers_the_incomplete_report() {
        let (root, source) = month_backfill_source("usage-backfill-events", far_day());
        let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
        events
            .send(DataEvent::UsageRequested(UsagePeriod::Days30))
            .unwrap();

        let first = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the first report arrives");
        assert!(!first.complete, "2026-11-22 is not in the ledger yet");

        let far = root.path.join("p/far.jsonl");
        let stream = events.clone();
        let ticker = thread::spawn(move || {
            for _ in 0..40 {
                if stream.send(changed(vec![far.clone()])).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        });

        let second = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the stored day brings a second report");
        assert_eq!(second.period, UsagePeriod::Days30);
        assert!(second.complete, "the stored day completes the period");
        assert!(within(second.usd, 4.0), "{}", second.usd);
        ticker.join().expect("the event stream ends");
        expect_no_report(&reports_rx, Duration::from_millis(500));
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
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
        events
            .send(DataEvent::UsageRequested(UsagePeriod::Days30))
            .unwrap();

        let first = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the first report arrives");
        assert!(!first.complete, "the rebuild is still in flight");
        let landed = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the landed rebuild re-delivers the report");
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

        events.send(DataEvent::OpenCodeChanged).unwrap();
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
        expect_no_report(&reports_rx, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_complete_usage_report_gets_no_follow_up_after_the_backfill_lands() {
        let (_root, source) = month_backfill_source("usage-backfill-complete", far_day());
        let (events, reports_rx, snapshots, handle) = spawn_usage_loop(source);
        events
            .send(DataEvent::UsageRequested(UsagePeriod::Hours24))
            .unwrap();

        let report = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the report arrives");
        assert_eq!(report.period, UsagePeriod::Hours24);
        assert!(report.complete);
        assert_eq!(report.points.len(), 24);

        next_matching_snapshot(&snapshots, Duration::from_secs(5), |snapshot| {
            snapshot.month_usd.is_some_and(|usd| within(usd, 4.0))
        });
        expect_no_report(&reports_rx, Duration::from_millis(500));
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
        let mut source = DataSource::new(
            SessionStore::new(root.path.clone(), vec!["-t3code-claude-title-".to_string()]),
            PriceTable::embedded(),
            clock,
            Utc,
        );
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
            Collapsed::Idle { today_usd } => {
                assert!(within(*today_usd, 8.0), "{today_usd}");
            }
            other => panic!("a hidden session must not make the island running: {other:?}"),
        }
    }

    #[test]
    fn a_period_switch_before_the_backfill_lands_redelivers_the_new_period() {
        let root = TempRoot::new("usage-backfill-switch");
        root.write(
            "p/near.jsonl",
            &dated_session("2026-11-29", "msg_near"),
            Some(epoch("2026-11-29T10:01:00Z")),
        );
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[day_of("2026-11-29T00:00:00Z")]),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let (events, reports_rx, _snapshots, handle) = spawn_usage_loop(source);
        events
            .send(DataEvent::UsageRequested(UsagePeriod::Days7))
            .unwrap();

        let first = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the weekly report arrives");
        assert_eq!(first.period, UsagePeriod::Days7);
        assert!(!first.complete, "2026-11-29 is not in the ledger yet");

        events
            .send(DataEvent::UsageRequested(UsagePeriod::Days30))
            .unwrap();
        let second = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the monthly report arrives");
        assert_eq!(second.period, UsagePeriod::Days30);
        assert!(!second.complete);

        let third = reports_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the stored day brings a second monthly report");
        assert_eq!(third.period, UsagePeriod::Days30);
        assert!(third.complete, "the stored day completes the month");
        assert!(within(third.usd, 4.0), "{}", third.usd);
        expect_no_report(&reports_rx, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    fn spawn_loop_counting(
        source: DataSource<Utc>,
        timings: LoopTimings,
        maintenance: Arc<AtomicUsize>,
    ) -> (
        Sender<DataEvent>,
        Receiver<IslandSnapshot>,
        thread::JoinHandle<()>,
    ) {
        let (events, receiver) = mpsc::channel();
        let (snapshots, snapshots_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            run_loop(
                source,
                receiver,
                timings,
                move |_| {
                    maintenance.fetch_add(1, Ordering::SeqCst);
                },
                move |snapshot| {
                    let _ = snapshots.send(snapshot);
                },
                |_| {},
            )
        });
        (events, snapshots_rx, handle)
    }

    fn maintenance_count(maintenance: &Arc<AtomicUsize>) -> usize {
        maintenance.load(Ordering::SeqCst)
    }

    fn spawned_source_with(
        root: &TempRoot,
        instant: &str,
        timings: LoopTimings,
    ) -> (Sender<DataEvent>, Receiver<IslandSnapshot>) {
        let (_, clock) = movable_clock(utc(instant));
        let (snapshots, snapshots_rx) = mpsc::channel();
        let events = spawn_data_thread_with(
            root.source(clock),
            timings,
            move |snapshot| {
                let _ = snapshots.send(snapshot);
            },
            |_| {},
        )
        .expect("the data thread starts");
        (events, snapshots_rx)
    }

    fn recreate_folder(path: &Path) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while fs::create_dir_all(path).is_err() {
            if Instant::now() >= deadline {
                panic!("the logs folder stays not recreatable");
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn maintenance_forgets_past_week_sessions_before_calling_back() {
        let root = TempRoot::new("maintenance-forgets");
        let old = format!(
            "{}\n{}",
            prompt("2026-11-20T10:00:00.000Z"),
            opus_line("2026-11-20T10:01:00.000Z", "msg_old", "end_turn")
        );
        root.write("p/old.jsonl", &old, None);
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, receiver) = mpsc::channel::<DataEvent>();
        let (left_over, left_over_rx) = mpsc::channel();
        let handle = thread::spawn(move || {
            run_loop(
                source,
                receiver,
                loop_timings(20, 50),
                move |source| {
                    let _ = left_over.send(source.forget_old());
                },
                |_| {},
                |_| {},
            )
        });

        let first = left_over_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("maintenance runs");
        assert_eq!(first, 0, "run_loop must forget the old session itself");
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn maintenance_waits_for_the_idle_rebuild() {
        let root = TempRoot::new("maintenance-early");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let maintenance = Arc::new(AtomicUsize::new(0));
        let (events, snapshots, handle) = spawn_loop_counting(
            root.source(clock),
            loop_timings(50, 10_000),
            Arc::clone(&maintenance),
        );
        next_snapshot(&snapshots, Duration::from_secs(2));

        thread::sleep(Duration::from_millis(300));
        assert_eq!(maintenance_count(&maintenance), 0);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn maintenance_runs_on_idle_timeouts() {
        let root = TempRoot::new("maintenance-timeouts");
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let maintenance = Arc::new(AtomicUsize::new(0));
        let (events, snapshots, handle) = spawn_loop_counting(
            root.source(clock),
            loop_timings(50, 100),
            Arc::clone(&maintenance),
        );
        next_snapshot(&snapshots, Duration::from_secs(2));

        thread::sleep(Duration::from_millis(1_100));
        assert!(
            maintenance_count(&maintenance) >= 2,
            "{}",
            maintenance_count(&maintenance)
        );
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn maintenance_runs_between_events_too() {
        let root = TempRoot::new("maintenance-events");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let file = root.path.join("p/s1.jsonl");
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let maintenance = Arc::new(AtomicUsize::new(0));
        let (events, snapshots, handle) = spawn_loop_counting(
            root.source(clock),
            loop_timings(20, 500),
            Arc::clone(&maintenance),
        );
        next_snapshot(&snapshots, Duration::from_secs(2));

        for _ in 0..45 {
            events.send(changed(vec![file.clone()])).unwrap();
            thread::sleep(Duration::from_millis(50));
        }
        thread::sleep(Duration::from_millis(1_200));
        assert!(
            maintenance_count(&maintenance) >= 2,
            "{}",
            maintenance_count(&maintenance)
        );
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn maintenance_holds_back_while_events_keep_coming() {
        let root = TempRoot::new("maintenance-hold");
        root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
        let file = root.path.join("p/s1.jsonl");
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let maintenance = Arc::new(AtomicUsize::new(0));
        let (events, snapshots, handle) = spawn_loop_counting(
            root.source(clock),
            loop_timings(20, 2_000),
            Arc::clone(&maintenance),
        );
        next_snapshot(&snapshots, Duration::from_secs(2));

        for _ in 0..3 {
            events.send(changed(vec![file.clone()])).unwrap();
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(maintenance_count(&maintenance), 0);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn the_data_thread_watches_a_logs_folder_created_after_start() {
        let root = TempRoot::missing("watch-appear");
        let (events, snapshots) =
            spawned_source_with(&root, "2026-11-25T10:05:00Z", loop_timings(50, 200));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(initial.today_usd, 0.0), "{:?}", initial.today_usd);

        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:03:00.000Z"),
            opus_line("2026-11-25T10:04:00.000Z", "msg_w1", "end_turn")
        );
        root.write("p/s1.jsonl", &content, None);
        let scanned = next_snapshot(&snapshots, Duration::from_secs(3));
        assert!(within(scanned.today_usd, 4.0), "{:?}", scanned.today_usd);

        append_line(
            &root.path.join("p/s1.jsonl"),
            &opus_line("2026-11-25T10:05:00.000Z", "msg_w2", "end_turn"),
        );
        let appended = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(appended.today_usd, 8.0), "{:?}", appended.today_usd);
        drop(events);
    }

    #[test]
    fn the_data_thread_rewatches_a_logs_folder_created_after_deletion() {
        let root = TempRoot::new("watch-recreate");
        let first = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            opus_line("2026-11-25T10:01:00.000Z", "msg_d1", "end_turn")
        );
        root.write("p/s1.jsonl", &first, None);
        let (events, snapshots) =
            spawned_source_with(&root, "2026-11-25T10:05:00Z", loop_timings(50, 200));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(initial.today_usd, 4.0), "{:?}", initial.today_usd);

        fs::remove_dir_all(&root.path).expect("the root is deletable");
        recreate_folder(&root.path);

        let second = format!(
            "{}\n{}",
            prompt("2026-11-25T10:02:00.000Z"),
            opus_line("2026-11-25T10:03:00.000Z", "msg_d2", "end_turn")
        );
        root.write("p/s2.jsonl", &second, None);
        let updated = next_snapshot(&snapshots, Duration::from_secs(3));
        assert!(within(updated.today_usd, 8.0), "{:?}", updated.today_usd);
        drop(events);
    }

    fn qwen_session(root: &TempRoot, name: &str) {
        let content = format!(
            "{}\n{}",
            prompt("2026-11-25T10:00:00.000Z"),
            assistant(
                "2026-11-25T10:01:00.000Z",
                "msg_q",
                "qwen3.8-flash-next",
                "end_turn",
                1_000_000,
                0,
            )
        );
        root.write(name, &content, None);
    }

    fn qwen_price(input: f64) -> BTreeMap<String, ModelPrice> {
        BTreeMap::from([(
            "qwen3.8-flash-next".to_string(),
            ModelPrice {
                input,
                output: 0.0,
                cache_read: 0.0,
                cache_write_5m: 0.0,
                cache_write_1h: 0.0,
                long_context: None,
            },
        )])
    }

    #[test]
    fn a_prices_event_repries_a_session_model_in_the_snapshot() {
        let root = TempRoot::new("loop-prices");
        qwen_session(&root, "p/s1.jsonl");
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 10_000));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(initial.today_usd, 0.0), "{:?}", initial.today_usd);

        events.send(DataEvent::Prices(qwen_price(1.0))).unwrap();

        let repriced = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(repriced.today_usd, 1.0), "{:?}", repriced.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn two_prices_events_in_one_window_keep_only_the_last() {
        let root = TempRoot::new("loop-prices-batch");
        qwen_session(&root, "p/s1.jsonl");
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(600, 10_000));
        next_snapshot(&snapshots, Duration::from_secs(2));

        events.send(DataEvent::Prices(qwen_price(1.0))).unwrap();
        events.send(DataEvent::Prices(qwen_price(2.0))).unwrap();

        let batched = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(batched.today_usd, 2.0), "{:?}", batched.today_usd);
        expect_no_snapshot(&snapshots, Duration::from_millis(500));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    pub(super) fn ms(instant: &str) -> i64 {
        utc(instant).timestamp_millis()
    }

    pub(super) fn opencode_db_in(root: &TempRoot) -> PathBuf {
        root.path.join("opencode.db")
    }

    pub(super) fn opencode_source(root: &TempRoot, db: &Path, instant: &str) -> DataSource<Utc> {
        let (_, clock) = movable_clock(utc(instant));
        root.source(clock).with_opencode(db.to_path_buf())
    }

    pub(super) fn completed_opus_answer(
        connection: &rusqlite::Connection,
        id: &str,
        session: &str,
        created: &str,
        updated: &str,
    ) {
        crate::opencode_source::fixtures::insert_answer(
            connection,
            id,
            session,
            "assistant",
            ms(created),
            ms(updated),
            &crate::opencode_source::fixtures::answer_data(
                ms(created),
                Some(ms(updated)),
                "claude-opus-5-5",
                1_000_000,
                0,
            ),
        );
    }

    #[test]
    fn a_cold_scan_reads_an_opencode_database_into_the_snapshot() {
        let root = TempRoot::new("opencode-scan");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:02:00Z")),
            ms("2026-11-25T10:05:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:00:00Z",
            "2026-11-25T10:01:00Z",
        );
        drop(connection);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");

        source.cold_scan().expect("the scan succeeds");

        let snapshot = source.snapshot();
        let row = snapshot
            .rows
            .iter()
            .find(|row| row.provider == Provider::OpenCode)
            .expect("the opencode session shows up");
        assert_eq!(row.name, "Fix the build");
        assert_eq!(row.running_since, None);
        assert!(within(row.cost_usd, 4.0), "{:?}", row.cost_usd);
        assert!(within(snapshot.today_usd, 4.0), "{:?}", snapshot.today_usd);
    }

    #[test]
    fn an_opencode_change_event_brings_a_new_answer_into_the_snapshot() {
        let root = TempRoot::new("opencode-loop");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 10_000));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(initial.rows.is_empty(), "{:?}", initial.rows);

        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:04:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:04:00Z",
            "2026-11-25T10:04:30Z",
        );
        events.send(DataEvent::OpenCodeChanged).unwrap();

        let updated = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(updated.rows.len(), 1, "{:?}", updated.rows);
        assert_eq!(updated.rows[0].name, "Fix the build");
        assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn the_maintenance_tick_reads_the_opencode_database_without_events() {
        let root = TempRoot::new("opencode-maintenance");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 100));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(initial.rows.is_empty(), "{:?}", initial.rows);

        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:03:00Z")),
            ms("2026-11-25T10:03:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:03:00Z",
            "2026-11-25T10:03:30Z",
        );

        let updated = next_snapshot(&snapshots, Duration::from_secs(3));
        assert!(within(updated.today_usd, 4.0), "{:?}", updated.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_running_agent_pulls_a_new_opencode_answer_in_without_an_event() {
        let root = TempRoot::new("opencode-poll-answer");
        root.write(
            "p/s1.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_m", "tool_use")
            ),
            None,
        );
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, poll_timings(50));

        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(initial.rows.len(), 1, "{:?}", initial.rows);
        assert_eq!(
            initial.rows[0].running_since,
            Some(utc("2026-11-25T10:00:00Z"))
        );

        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:04:00Z"),
            Some(ms("2026-11-25T10:04:30Z")),
            ms("2026-11-25T10:04:30Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:04:00Z",
            "2026-11-25T10:04:30Z",
        );

        let updated = loop {
            let snapshot = next_snapshot(&snapshots, Duration::from_secs(3));
            if within(snapshot.today_usd, 8.0) {
                break snapshot;
            }
        };
        assert_eq!(updated.rows.len(), 2, "{:?}", updated.rows);
        assert!(within(updated.today_usd, 8.0), "{:?}", updated.today_usd);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn an_opencode_session_going_idle_shows_in_the_snapshot_without_an_event() {
        let root = TempRoot::new("opencode-poll-idle");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:00:30Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:00:00Z",
            "2026-11-25T10:00:30Z",
        );
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, poll_timings(50));

        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(initial.rows.len(), 1, "{:?}", initial.rows);
        assert_eq!(
            initial.rows[0].running_since,
            Some(utc("2026-11-25T10:00:00Z"))
        );

        connection
            .execute(
                "update session_v2 set time_idle = ?1, time_updated = ?1 where id = 's1'",
                rusqlite::params![ms("2026-11-25T10:05:00Z")],
            )
            .expect("the session goes idle");

        let settled = next_snapshot(&snapshots, Duration::from_secs(3));
        assert_eq!(settled.rows[0].running_since, None, "{:?}", settled.rows);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_poll_of_an_unchanged_opencode_database_does_not_read_it() {
        let root = TempRoot::new("opencode-poll-stamp");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let at = ms("2026-11-25T10:00:00Z");
        connection.execute_batch("begin").expect("the batch starts");
        for session in 0..50 {
            let id = format!("s{session}");
            crate::opencode_source::fixtures::insert_session(&connection, &id, at, Some(at), at);
            for answer in 0..100 {
                crate::opencode_source::fixtures::insert_answer(
                    &connection,
                    &format!("m{session}_{answer:03}"),
                    &id,
                    "assistant",
                    at,
                    at,
                    &crate::opencode_source::fixtures::answer_data(
                        at,
                        Some(at),
                        "claude-opus-5-5",
                        1,
                        0,
                    ),
                );
            }
        }
        connection
            .execute_batch("commit;")
            .expect("the batch commits");
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");

        let timings = poll_timings(50);
        for _ in 0..10 {
            if source.opencode_unchanged() {
                break;
            }
            poll_opencode(&mut source, timings);
        }
        assert!(
            source.opencode_unchanged(),
            "the change stamp of an untouched database must settle after a few polls"
        );

        let polls = 200;
        let warm_up_reads = source.opencode.as_ref().expect("opencode is wired").reads;
        for _ in 0..polls {
            poll_opencode(&mut source, timings);
        }
        let part = source.opencode.as_ref().expect("opencode is wired");
        assert!(!part.warned, "a poll could not read the database");
        assert_eq!(
            part.reads,
            warm_up_reads,
            "200 polls of an unchanged database consulted the reader {} times",
            part.reads - warm_up_reads
        );

        let at = ms("2026-11-25T10:04:30Z");
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "m_live",
            "s0",
            "assistant",
            at,
            at + 5,
            &crate::opencode_source::fixtures::answer_data(
                at,
                Some(at + 5),
                "claude-opus-5-5",
                1_000,
                0,
            ),
        );
        poll_opencode(&mut source, timings);
        let part = source.opencode.as_ref().expect("opencode is wired");
        assert_eq!(
            part.reads,
            warm_up_reads + 1,
            "a poll of a changed database did not consult the reader exactly once"
        );
        drop(connection);
    }

    #[test]
    fn an_idle_island_never_reads_the_opencode_database() {
        let root = TempRoot::new("opencode-poll-quiet");
        root.write(
            "p/s1.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_a", "end_turn")
            ),
            None,
        );
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        connection
            .execute_batch("pragma journal_mode = delete")
            .expect("the journal switches to delete");
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:01:00Z")),
            ms("2026-11-25T10:01:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:00:00Z",
            "2026-11-25T10:01:00Z",
        );
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, poll_timings(50));

        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(within(initial.today_usd, 8.0), "{:?}", initial.today_usd);
        assert!(
            initial.rows.iter().all(|row| row.running_since.is_none()),
            "{:?}",
            initial.rows
        );

        connection
            .execute_batch("begin exclusive")
            .expect("the write lock holds");
        thread::sleep(Duration::from_millis(400));

        let file = root.path.join("p/s1.jsonl");
        append_line(
            &file,
            &opus_line("2026-11-25T10:03:00.000Z", "msg_b", "end_turn"),
        );
        let sent = Instant::now();
        events.send(changed(vec![file])).unwrap();
        let updated = next_snapshot(&snapshots, Duration::from_secs(3));
        let took = sent.elapsed();

        connection
            .execute_batch("commit;")
            .expect("the writer commits");
        drop(events);
        handle.join().expect("the loop thread ends");
        assert!(within(updated.today_usd, 12.0), "{:?}", updated.today_usd);
        assert!(
            took < Duration::from_millis(500),
            "the idle loop waited on the locked database: {took:?}"
        );
    }

    #[test]
    fn an_opencode_database_created_after_the_island_started_is_read() {
        let root = TempRoot::new("opencode-late-db");
        let db = opencode_db_in(&root);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        assert!(within(source.snapshot().today_usd, 0.0));

        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            None,
            ms("2026-11-25T10:04:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:04:00Z",
            "2026-11-25T10:04:30Z",
        );
        for _ in 0..3 {
            source.read_opencode(OpencodeRead::New);
        }

        assert!(
            within(source.snapshot().today_usd, 4.0),
            "OpenCode installed while the island runs is never shown: today = {:?}",
            source.snapshot().today_usd
        );
    }

    #[test]
    fn a_week_read_that_fails_on_a_lock_keeps_the_opencode_data_already_shown() {
        let root = TempRoot::new("opencode-week-lock");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        connection
            .execute_batch("pragma journal_mode = delete")
            .expect("the journal switches to delete");
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:01:00Z")),
            ms("2026-11-25T10:01:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:00:00Z",
            "2026-11-25T10:01:00Z",
        );
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        assert!(within(source.snapshot().today_usd, 4.0));

        connection
            .execute_batch("begin exclusive")
            .expect("the write lock holds");
        source.read_opencode(OpencodeRead::Week(week_start(
            utc("2026-11-25T10:05:00Z"),
            &Utc,
        )));
        connection
            .execute_batch("commit;")
            .expect("the writer commits");

        assert!(
            within(source.snapshot().today_usd, 4.0),
            "a failed week read emptied the OpenCode sessions: today = {:?}",
            source.snapshot().today_usd
        );
    }

    #[test]
    fn opencode_data_resumes_after_a_lock_longer_than_the_busy_timeout() {
        let root = TempRoot::new("opencode-resume");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        connection
            .execute_batch("pragma journal_mode = delete")
            .expect("the journal switches to delete");
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-25T10:00:00Z"),
            Some(ms("2026-11-25T10:01:00Z")),
            ms("2026-11-25T10:01:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-25T10:00:00Z",
            "2026-11-25T10:01:00Z",
        );
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        assert!(within(source.snapshot().today_usd, 4.0));

        connection
            .execute_batch("begin exclusive")
            .expect("the write lock holds");
        source.read_opencode(OpencodeRead::New);
        connection
            .execute_batch("commit;")
            .expect("the writer commits");
        completed_opus_answer(
            &connection,
            "m2",
            "s1",
            "2026-11-25T10:04:00Z",
            "2026-11-25T10:04:30Z",
        );
        for _ in 0..3 {
            source.read_opencode(OpencodeRead::New);
        }

        assert!(
            within(source.snapshot().today_usd, 8.0),
            "after one failed read the island never reads OpenCode again: today = {:?}",
            source.snapshot().today_usd
        );
    }

    #[test]
    fn a_week_without_opencode_activity_stores_no_sessions() {
        let root = TempRoot::new("opencode-history");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        connection.execute_batch("begin").expect("the batch starts");
        for session in 0..1_500_i64 {
            let at = ms("2026-06-01T00:00:00Z") + session * 3_600_000;
            crate::opencode_source::fixtures::insert_session(
                &connection,
                &format!("old{session}"),
                at,
                Some(at + 60_000),
                at + 60_000,
            );
        }
        connection
            .execute_batch("commit;")
            .expect("the batch commits");
        drop(connection);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let after_cold = source
            .opencode
            .as_ref()
            .expect("opencode is wired")
            .store
            .sessions()
            .count();

        source.read_opencode(OpencodeRead::New);

        let after_first_tick = source
            .opencode
            .as_ref()
            .expect("opencode is wired")
            .store
            .sessions()
            .count();
        assert_eq!(
            (after_cold, after_first_tick),
            (0, 0),
            "with no session updated this week, the first read_new must not read every session_v2 row ever written"
        );
    }

    #[test]
    fn a_write_to_the_wal_file_reaches_the_loop_as_an_opencode_change() {
        let root = TempRoot::new("opencode-wal-notify");
        let db = opencode_db_in(&root);
        let (events, receiver) = mpsc::channel::<DataEvent>();
        let watcher = attach_opencode_watcher(&db, events).expect("the database folder is watched");
        let wal = root.path.join("opencode.db-wal");

        let deadline = Instant::now() + Duration::from_secs(10);
        let mut byte = 0_u8;
        let seen = loop {
            byte = byte.wrapping_add(1);
            fs::write(&wal, [byte]).expect("the wal file is written");
            match receiver.recv_timeout(Duration::from_millis(100)) {
                Ok(event) => break event,
                Err(RecvTimeoutError::Disconnected) => panic!("the event channel is gone"),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= deadline => {
                    panic!("no OpenCodeChanged event arrived for the wal file")
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        assert_eq!(seen, DataEvent::OpenCodeChanged);
        drop(watcher);
    }

    fn months_long_fixture(path: &Path, answers: i64, content: usize) {
        let connection = crate::opencode_source::fixtures::create_fixture_db(path, false);
        connection.execute_batch("begin").expect("the batch starts");
        let start = ms("2026-08-01T00:00:00Z");
        let end = ms("2026-11-25T10:00:00Z");
        let step = (end - start) / answers;
        let text = "q".repeat(content);
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "long",
            start,
            Some(end + 1),
            end + 1,
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 0.002 * answers as f64,
                input: 1200 * answers,
                output: 300 * answers,
                reasoning: 0,
                cache_read: 9000 * answers,
                cache_write: 0,
                model: Some(r#"{"id":"qwen3.8-flash-next","providerID":"gateway"}"#),
            },
        );
        for a in 0..answers {
            let at = start + a * step;
            let data = format!(
                r#"{{"time":{{"created":{at},"completed":{at}}},"model":{{"id":"qwen3.8-flash-next","providerID":"gateway"}},"cost":0.002,"tokens":{{"input":1200,"output":300,"cache":{{"read":9000,"write":0}}}},"content":[{{"type":"text","text":"{text}"}}]}}"#
            );
            crate::opencode_source::fixtures::insert_answer(
                &connection,
                &format!("msg_{a:026}"),
                "long",
                "assistant",
                at,
                at,
                &data,
            );
            crate::opencode_source::fixtures::insert_answer(
                &connection,
                &format!("usr_{a:026}"),
                "long",
                "user",
                at,
                at,
                "{}",
            );
        }
        connection.execute_batch("commit;").expect("commits");
    }

    pub(super) fn k5d_answer(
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

    pub(super) fn k5d_row_cost(source: &DataSource<Utc>) -> f64 {
        source
            .snapshot()
            .rows
            .iter()
            .filter(|row| row.provider == Provider::OpenCode)
            .map(|row| row.cost_usd)
            .sum()
    }

    pub(super) fn k5d_opus() -> &'static str {
        r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#
    }

    fn k5d_cross_week(name: &str, session_updated: &str) -> (f64, f64) {
        let root = TempRoot::new(name);
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let started = ms("2026-11-29T23:59:00Z");
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "cross",
            started,
            None,
            ms(session_updated),
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 0.0,
                input: 0,
                output: 0,
                reasoning: 0,
                cache_read: 0,
                cache_write: 0,
                model: Some(r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#),
            },
        );
        let million = r#"{"input":1000000,"output":0}"#;
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "a1",
            "cross",
            "assistant",
            started,
            started,
            &k5d_answer(started, None, k5d_opus(), r#"{"input":0,"output":0}"#, "0"),
        );

        let (seconds, clock) = movable_clock(utc("2026-11-30T00:00:30Z"));
        let mut running = root.source(clock).with_opencode(db.clone());
        running.cold_scan().expect("the Monday start reads");

        let done = ms("2026-11-30T00:02:00Z");
        connection
            .execute(
                "update session_message set time_updated = ?1, data = ?2 where id = 'a1'",
                rusqlite::params![
                    done,
                    k5d_answer(started, Some(done), k5d_opus(), million, "0")
                ],
            )
            .expect("the answer completes");
        connection
            .execute(
                "update session_v2 set time_idle = ?1, time_updated = ?1, cost = 4.0 \
                 where id = 'cross'",
                rusqlite::params![done],
            )
            .expect("the session closes");
        seconds.store(utc("2026-11-30T00:03:00Z").timestamp(), Ordering::SeqCst);
        running.forget_old();
        running.read_opencode(OpencodeRead::New);

        let (_, clock) = movable_clock(utc("2026-11-30T00:03:00Z"));
        let mut restarted = root.source(clock).with_opencode(db);
        restarted.cold_scan().expect("the restart reads");

        (k5d_row_cost(&running), k5d_row_cost(&restarted))
    }

    #[test]
    fn an_answer_started_before_the_week_and_finished_after_it_is_counted() {
        let (running_row, restarted_row) = k5d_cross_week("k5d-cross-week", "2026-11-29T23:59:00Z");
        eprintln!(
            "k5d cross-week answer, session row last touched on Sunday: running ${running_row:.2}, after a restart ${restarted_row:.2}"
        );
        assert!(
            (running_row - restarted_row).abs() < 1e-6,
            "an answer begun at 23:59 on Sunday and finished on Monday: the running island shows ${running_row:.2}, a restart ${restarted_row:.2}"
        );
        assert!(
            within(running_row, 4.0),
            "the whole session must be counted once from the totals: ${running_row:.2}"
        );
    }

    #[test]
    fn an_answer_streaming_over_the_week_start_in_a_session_touched_on_monday_is_counted() {
        let (running_row, restarted_row) =
            k5d_cross_week("k5d-cross-week-touched", "2026-11-30T00:00:10Z");
        eprintln!(
            "k5d cross-week answer, session row touched at 00:00:10 Monday: running ${running_row:.2}, after a restart ${restarted_row:.2}"
        );
        assert!(
            (running_row - restarted_row).abs() < 1e-6,
            "an answer streaming over midnight: the running island shows ${running_row:.2}, a restart ${restarted_row:.2}"
        );
        assert!(
            within(running_row, 4.0),
            "the streaming answer must be counted once through the totals: ${running_row:.2}"
        );
    }

    #[test]
    fn an_own_price_never_changes_the_row_of_a_session_opencode_priced() {
        let root = TempRoot::new("k5e-reprice");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let old = ms("2026-11-10T10:00:00Z");
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "old",
            ms("2026-11-25T10:04:00Z"),
            Some(ms("2026-11-25T10:05:00Z")),
            ms("2026-11-25T10:05:00Z"),
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 4.0,
                input: 1_000_000,
                output: 0,
                reasoning: 0,
                cache_read: 0,
                cache_write: 0,
                model: Some(r#"{"id":"qwen3.8-flash-next"}"#),
            },
        );
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "oct",
            "old",
            "assistant",
            old,
            old,
            &k5d_answer(
                old,
                Some(old),
                r#"{"id":"qwen3.8-flash-next"}"#,
                r#"{"input":1000000,"output":0}"#,
                "0",
            ),
        );
        drop(connection);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock).with_opencode(db);
        source.cold_scan().expect("the scan reads");
        assert!(
            within(k5d_row_cost(&source), 4.0),
            "the row is OpenCode's own session cost"
        );

        source.set_price_overrides(qwen_price(1.0));

        assert!(
            within(k5d_row_cost(&source), 4.0),
            "an own price changes the day and week sums, never OpenCode's session cost: {:?}",
            k5d_row_cost(&source)
        );
    }

    fn claude_prompt_line(at: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{at}","message":{{"role":"user","content":"Go"}}}}"#
        )
    }

    fn claude_assistant_line(at: &str, id: &str, model: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{at}","requestId":"req_{id}","message":{{"id":"{id}","model":"{model}","stop_reason":"end_turn","usage":{{"input_tokens":1000,"output_tokens":10}}}}}}"#
        )
    }

    #[test]
    fn models_used_before_the_week_are_not_labelled_priced_by_the_agent() {
        let root = TempRoot::new("k5d-labels");
        let log = [
            claude_prompt_line("2026-11-27T10:00:00.000Z"),
            claude_assistant_line("2026-11-27T10:00:05.000Z", "msg_old", "gpt-mystery-1"),
            claude_prompt_line("2026-11-30T10:00:00.000Z"),
            claude_assistant_line("2026-11-30T10:00:05.000Z", "msg_new", "claude-opus-5-5"),
        ]
        .join("\n");
        root.write("p/long.jsonl", &log, None);
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let old = ms("2026-11-27T10:00:00Z");
        let now = ms("2026-11-30T10:00:00Z");
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "oc",
            now,
            Some(now + 1_000),
            now + 1_000,
        );
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "old",
            "oc",
            "assistant",
            old,
            old,
            &k5d_answer(
                old,
                Some(old),
                r#"{"id":"old-model","providerID":"gateway"}"#,
                r#"{"input":1000,"output":10}"#,
                "0",
            ),
        );
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "new",
            "oc",
            "assistant",
            now,
            now,
            &k5d_answer(
                now,
                Some(now),
                r#"{"id":"new-model","providerID":"gateway"}"#,
                r#"{"input":1000,"output":10}"#,
                "0.5",
            ),
        );
        drop(connection);

        let (_, clock) = movable_clock(utc("2026-11-30T12:00:00Z"));
        let mut source = root.source(clock).with_opencode(db);
        source.cold_scan().expect("both sources read");
        let snapshot = source.snapshot();
        let rows = crate::settings_window::price_rows(
            &snapshot.models_seen,
            &BTreeMap::new(),
            &PriceTable::embedded(),
            &snapshot.unpriced_models,
            &snapshot.reported_models,
        );
        let label = |model: &str| {
            rows.iter()
                .find(|row| row.model == model)
                .map(|row| row.builtin.clone())
        };
        eprintln!(
            "k5d labels: seen {:?}, unpriced {:?}, reported {:?}",
            snapshot.models_seen, snapshot.unpriced_models, snapshot.reported_models
        );
        let agent = "Priced by the agent that ran it";
        assert_ne!(
            label("gpt-mystery-1"),
            Some(agent.to_string()),
            "Claude Code never prices an answer, yet a model it used last Friday reads as priced by the agent"
        );
        assert_ne!(
            label("gateway/old-model"),
            Some(agent.to_string()),
            "OpenCode reported no cost for gateway/old-model, yet it reads as priced by the agent"
        );
        assert_eq!(
            label("gateway/new-model"),
            Some(agent.to_string()),
            "OpenCode priced gateway/new-model at $0.50 this week, so it must read as priced by the agent"
        );
    }

    #[test]
    fn a_model_priced_only_in_the_session_totals_is_labelled_priced_by_the_agent() {
        let root = TempRoot::new("k5e-labels");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let now = ms("2026-11-30T10:00:00Z");
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "oc",
            now,
            Some(now + 1_000),
            now + 1_000,
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 5.0,
                input: 1_000_000,
                output: 0,
                reasoning: 0,
                cache_read: 0,
                cache_write: 0,
                model: Some(r#"{"id":"mystery-1","providerID":"gateway"}"#),
            },
        );
        drop(connection);

        let (_, clock) = movable_clock(utc("2026-11-30T12:00:00Z"));
        let mut source = root.source(clock).with_opencode(db);
        source.cold_scan().expect("the scan reads");
        let snapshot = source.snapshot();
        let rows = crate::settings_window::price_rows(
            &snapshot.models_seen,
            &BTreeMap::new(),
            &PriceTable::embedded(),
            &snapshot.unpriced_models,
            &snapshot.reported_models,
        );
        let agent = "Priced by the agent that ran it";
        let row = rows
            .iter()
            .find(|row| row.model == "gateway/mystery-1")
            .expect("the totals model reaches the price list");
        assert_eq!(
            row.builtin, agent,
            "OpenCode reported $5.00 for the session this model ran, so it must read as priced by the agent"
        );
        assert!(
            snapshot.unpriced_models.is_empty(),
            "{:?}",
            snapshot.unpriced_models
        );
    }

    #[test]
    fn a_forty_thousand_answer_session_since_august_stores_only_this_week_answers() {
        let root = TempRoot::new("opencode-months");
        let db = opencode_db_in(&root);
        months_long_fixture(&db, 40_000, 2_048);
        let week_answers = {
            let connection = rusqlite::Connection::open(&db).expect("the fixture opens");
            connection
                .query_row(
                    "select count(*) from session_message \
                     where type = 'assistant' and time_created >= ?1",
                    rusqlite::params![ms("2026-11-23T00:00:00Z")],
                    |row| row.get::<_, i64>(0),
                )
                .expect("the count reads")
        };
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");

        let started = Instant::now();
        source.cold_scan().expect("the scan succeeds");
        let cold = started.elapsed();

        let session = source
            .opencode
            .as_ref()
            .expect("opencode is wired")
            .store
            .sessions()
            .next()
            .expect("the session is there");
        let stored = session.message_count();
        let snapshot = source.snapshot();
        let row = snapshot
            .rows
            .iter()
            .find(|row| row.provider == Provider::OpenCode)
            .expect("the opencode session shows up");
        eprintln!(
            "k5e: one session of 40 000 answers since August: cold read {cold:?}, stored {stored}, row ${:.2}, week ${:.2}",
            row.cost_usd, snapshot.week_usd
        );
        assert!(
            cold < std::time::Duration::from_secs(2),
            "a cold read of the 40 000-answer fixture must not crawl: {cold:?}"
        );
        assert!(
            stored as i64 == week_answers,
            "only this week's {week_answers} answers may be stored individually, the session keeps {stored}"
        );
        assert!(
            (row.cost_usd - 80.0).abs() < 0.01,
            "the row must cost OpenCode's own whole-session total: {:?}",
            row.cost_usd
        );
        assert!(
            snapshot
                .reported_models
                .iter()
                .any(|model| model == "gateway/qwen3.8-flash-next"),
            "the totals-priced model must read as priced by the agent: {:?}",
            snapshot.reported_models
        );
    }

    #[test]
    fn twenty_new_reads_of_a_loaded_opencode_database_are_measured() {
        let root = TempRoot::new("opencode-poll-cost");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let at = ms("2026-11-25T10:00:00Z");
        connection.execute_batch("begin").expect("the batch starts");
        for session in 0..50 {
            let id = format!("s{session}");
            crate::opencode_source::fixtures::insert_session(&connection, &id, at, Some(at), at);
            for answer in 0..100 {
                crate::opencode_source::fixtures::insert_answer(
                    &connection,
                    &format!("m{session}_{answer:03}"),
                    &id,
                    "assistant",
                    at,
                    at,
                    &crate::opencode_source::fixtures::answer_data(
                        at,
                        None,
                        "claude-opus-5-5",
                        1,
                        0,
                    ),
                );
            }
        }
        connection
            .execute_batch("commit;")
            .expect("the batch commits");
        drop(connection);
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");

        let mut runs: Vec<Duration> = Vec::new();
        for _ in 0..20 {
            let started = Instant::now();
            source.read_opencode(OpencodeRead::New);
            runs.push(started.elapsed());
        }
        runs.sort();
        eprintln!(
            "opencode poll cost: 20 new reads of 50 sessions and 5 000 answers, median {:?}, max {:?}",
            runs[10], runs[19]
        );

        assert_eq!(
            source
                .opencode
                .as_ref()
                .expect("opencode is wired")
                .store
                .sessions()
                .count(),
            50
        );
        assert!(
            runs[19] < Duration::from_secs(2),
            "a poll read must not crawl: {:?}",
            runs[19]
        );
    }

    struct LinkedFixture {
        root: TempRoot,
        opencode: PathBuf,
        t3: PathBuf,
    }

    fn linked_fixture(name: &str) -> LinkedFixture {
        let root = TempRoot::new(name);
        root.write(
            "p/parent.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_p", "end_turn")
            ),
            None,
        );
        let opencode = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&opencode, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "ses_qwen",
            ms("2026-11-25T10:02:00Z"),
            Some(ms("2026-11-25T10:04:00Z")),
            ms("2026-11-25T10:04:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "ses_qwen",
            "2026-11-25T10:02:00Z",
            "2026-11-25T10:03:00Z",
        );
        let t3 = root.path.join("statev2.sqlite");
        LinkedFixture { root, opencode, t3 }
    }

    fn link_qwen_to_parent(t3: &Path) {
        use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
        let connection = create_t3_db(t3);
        insert_link(
            &connection,
            &Thread {
                thread: "t-parent",
                provider: "claudeAgent",
                native_id: Some("parent"),
            },
            &Thread {
                thread: "t-qwen",
                provider: "opencode",
                native_id: Some("ses_qwen"),
            },
            "2026-11-25T10:02:00.000Z",
        );
    }

    fn linked_source(fixture: &LinkedFixture) -> DataSource<Utc> {
        opencode_source(&fixture.root, &fixture.opencode, "2026-11-25T10:05:00Z")
            .with_t3(fixture.t3.clone())
    }

    fn assert_one_folded_row(snapshot: &IslandSnapshot) {
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "parent");
        assert_eq!(snapshot.rows[0].provider, Provider::Claude);
        assert!(
            within(snapshot.rows[0].cost_usd, 8.0),
            "{:?}",
            snapshot.rows[0].cost_usd
        );
        assert!(within(snapshot.today_usd, 8.0), "{:?}", snapshot.today_usd);
    }

    #[test]
    fn a_cold_scan_folds_a_t3_child_into_its_parent_row() {
        let fixture = linked_fixture("t3-scan");
        link_qwen_to_parent(&fixture.t3);
        let mut source = linked_source(&fixture);

        source.cold_scan().expect("the scan succeeds");

        assert_one_folded_row(&source.snapshot());
    }

    #[test]
    fn the_maintenance_tick_reads_t3_links_made_after_the_start() {
        let fixture = linked_fixture("t3-maintenance");
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(50, 100));
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(initial.rows.len(), 2, "{:?}", initial.rows);

        link_qwen_to_parent(&fixture.t3);

        assert_one_folded_row(&next_snapshot(&snapshots, Duration::from_secs(3)));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn an_unreadable_t3_database_keeps_the_links_and_a_missing_one_drops_them() {
        let fixture = linked_fixture("t3-broken");
        link_qwen_to_parent(&fixture.t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        assert_one_folded_row(&source.snapshot());

        fs::write(&fixture.t3, "not a database").unwrap();
        source.read_t3();
        assert_one_folded_row(&source.snapshot());

        fs::remove_file(&fixture.t3).unwrap();
        source.read_t3();
        assert_eq!(source.snapshot().rows.len(), 2);
    }

    #[test]
    fn rereading_the_same_links_does_not_grow_them() {
        let fixture = linked_fixture("t3-reread");
        link_qwen_to_parent(&fixture.t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        for _ in 0..5 {
            source.read_t3();
        }
        let kept = source.t3.as_ref().map_or(0, |part| part.links.len());
        assert_eq!(kept, 1);
    }

    #[test]
    fn a_link_updated_before_the_week_start_is_not_used() {
        use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
        let fixture = linked_fixture("t3-old-link");
        let connection = create_t3_db(&fixture.t3);
        insert_link(
            &connection,
            &Thread {
                thread: "t-parent",
                provider: "claudeAgent",
                native_id: Some("parent"),
            },
            &Thread {
                thread: "t-qwen",
                provider: "opencode",
                native_id: Some("ses_qwen"),
            },
            "2026-11-22T23:59:59.999Z",
        );
        drop(connection);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        assert_eq!(source.snapshot().rows.len(), 2);
    }

    fn linked_source_without_the_child(name: &str) -> (LinkedFixture, rusqlite::Connection) {
        let fixture = linked_fixture(name);
        fs::remove_file(&fixture.opencode).unwrap();
        let connection =
            crate::opencode_source::fixtures::create_fixture_db(&fixture.opencode, true);
        (fixture, connection)
    }

    fn add_the_child(connection: &rusqlite::Connection) {
        crate::opencode_source::fixtures::insert_session(
            connection,
            "ses_qwen",
            ms("2026-11-25T10:02:00Z"),
            Some(ms("2026-11-25T10:04:00Z")),
            ms("2026-11-25T10:04:00Z"),
        );
        completed_opus_answer(
            connection,
            "m1",
            "ses_qwen",
            "2026-11-25T10:02:00Z",
            "2026-11-25T10:03:00Z",
        );
    }

    #[test]
    fn a_new_child_folds_in_the_same_update_that_brings_it() {
        let (fixture, connection) = linked_source_without_the_child("t3-new-child");
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            1
        );

        link_qwen_to_parent(&fixture.t3);
        add_the_child(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();

        assert_one_folded_row(&next_snapshot(&snapshots, Duration::from_secs(2)));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn an_update_without_a_new_session_does_not_read_the_links() {
        let fixture = linked_fixture("t3-no-new-session");
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            2
        );

        link_qwen_to_parent(&fixture.t3);
        append_line(
            &fixture.root.path.join("p/parent.jsonl"),
            &opus_line("2026-11-25T10:04:30.000Z", "msg_q", "end_turn"),
        );
        events
            .send(changed(vec![fixture.root.path.join("p/parent.jsonl")]))
            .unwrap();

        let after = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(after.rows.len(), 2, "{:?}", after.rows);
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    fn claude_thread(
        thread: &'static str,
        id: &'static str,
    ) -> crate::t3_source::fixtures::Thread<'static> {
        crate::t3_source::fixtures::Thread {
            thread,
            provider: "claudeAgent",
            native_id: Some(id),
        }
    }

    #[test]
    fn a_new_claude_child_from_files_folds_in_the_same_update() {
        let fixture = linked_fixture("t3-claude-kid");
        let db = crate::t3_source::fixtures::create_t3_db(&fixture.t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            2
        );

        crate::t3_source::fixtures::insert_link(
            &db,
            &claude_thread("t-parent", "parent"),
            &claude_thread("t-kid", "kid"),
            "2026-11-25T10:02:00.000Z",
        );
        drop(db);
        fixture.root.write(
            "p/kid.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:02:00.000Z"),
                opus_line("2026-11-25T10:03:00.000Z", "msg_k", "end_turn")
            ),
            None,
        );
        events
            .send(changed(vec![fixture.root.path.join("p/kid.jsonl")]))
            .unwrap();

        let after = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(after.rows.len(), 2, "{:?}", after.rows);
        assert!(
            after.rows.iter().all(|row| row.name != "kid"),
            "{:?}",
            after.rows
        );
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    fn rows_by_cost(snapshot: &IslandSnapshot) -> Vec<(String, f64)> {
        snapshot
            .rows
            .iter()
            .map(|row| (row.name.clone(), row.cost_usd))
            .collect()
    }

    fn second_child_answer(connection: &rusqlite::Connection) {
        completed_opus_answer(
            connection,
            "m2",
            "ses_qwen",
            "2026-11-25T10:04:10Z",
            "2026-11-25T10:04:20Z",
        );
    }

    #[test]
    fn a_link_written_after_the_child_appeared_folds_on_the_childs_next_update() {
        let (fixture, connection) = linked_source_without_the_child("t3-late-link");
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            1
        );
        add_the_child(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            2
        );

        link_qwen_to_parent(&fixture.t3);
        second_child_answer(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();

        let next = next_snapshot(&snapshots, Duration::from_secs(2));
        drop(events);
        handle.join().expect("the loop thread ends");
        assert_eq!(next.rows.len(), 1, "{:?}", rows_by_cost(&next));
        assert_eq!(next.rows[0].name, "parent");
        assert!(
            within(next.rows[0].cost_usd, 12.0),
            "{:?}",
            rows_by_cost(&next)
        );
    }

    fn rollback_journal_t3(path: &Path) -> rusqlite::Connection {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch(
            "pragma journal_mode = delete;
             create table orchestration_v2_projection_subagents (thread_id text, child_thread_id text, provider text, origin text, updated_at text);
             create table orchestration_v2_projection_provider_threads (thread_id text primary key, provider text, driver text, payload_json text);",
        )
        .unwrap();
        db
    }

    fn lock_exclusively(db: &rusqlite::Connection) {
        db.execute_batch(
            "begin exclusive; insert into orchestration_v2_projection_subagents values ('x', 'y', 'z', 'app_owned', 'w');",
        )
        .unwrap();
    }

    fn one_locked_read(path: &Path) -> Duration {
        let started = Instant::now();
        let outcome = read_links(path, utc("2026-11-23T00:00:00Z"));
        assert!(outcome.is_err());
        started.elapsed()
    }

    #[test]
    fn a_new_session_in_a_maintenance_update_reads_t3_once() {
        let (fixture, connection) = linked_source_without_the_child("t3-read-once");
        let t3 = rollback_journal_t3(&fixture.t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        lock_exclusively(&t3);
        let one_read = one_locked_read(&fixture.t3);
        let maintenance = Arc::new(AtomicUsize::new(0));
        let (events, snapshots, handle) =
            spawn_loop_counting(source, loop_timings(400, 300), Arc::clone(&maintenance));
        let _ = next_snapshot(&snapshots, Duration::from_secs(2));
        let waited = Instant::now();
        while maintenance_count(&maintenance) == 0 && waited.elapsed() < Duration::from_secs(5) {
            std::thread::yield_now();
        }
        let before = maintenance_count(&maintenance);

        add_the_child(&connection);
        let sent = Instant::now();
        events.send(DataEvent::OpenCodeChanged).unwrap();
        let _ = next_snapshot(&snapshots, Duration::from_secs(6));
        let took = sent.elapsed();
        let after = maintenance_count(&maintenance);

        t3.execute_batch("rollback").unwrap();
        drop(events);
        handle.join().expect("the loop thread ends");
        assert_eq!(after, before + 1);
        assert!(
            took < Duration::from_millis(400) + one_read * 3 / 2,
            "two T3 reads in one update: {} ms, one read {} ms",
            took.as_millis(),
            one_read.as_millis()
        );
    }

    #[test]
    fn an_unlinked_session_stops_reading_t3_after_the_link_wait() {
        let (fixture, connection) = linked_source_without_the_child("t3-link-wait");
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let timings = LoopTimings {
            link_wait: Duration::from_millis(200),
            ..loop_timings(20, 60_000)
        };
        let (events, snapshots, handle) = spawn_loop(source, timings);
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            1
        );
        add_the_child(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            2
        );
        thread::sleep(Duration::from_millis(400));

        link_qwen_to_parent(&fixture.t3);
        second_child_answer(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();

        let next = next_snapshot(&snapshots, Duration::from_secs(2));
        drop(events);
        handle.join().expect("the loop thread ends");
        assert_eq!(next.rows.len(), 2, "{:?}", rows_by_cost(&next));
    }

    fn opencode_thread(
        thread: &'static str,
        id: &'static str,
    ) -> crate::t3_source::fixtures::Thread<'static> {
        crate::t3_source::fixtures::Thread {
            thread,
            provider: "opencode",
            native_id: Some(id),
        }
    }

    fn link_qwen_to_parent_in(db: &rusqlite::Connection) {
        crate::t3_source::fixtures::insert_link(
            db,
            &claude_thread("t-parent", "parent"),
            &opencode_thread("t-qwen", "ses_qwen"),
            "2026-11-25T10:02:00.000Z",
        );
    }

    fn timed_parent_update(
        fixture: &LinkedFixture,
        events: &Sender<DataEvent>,
        snapshots: &Receiver<IslandSnapshot>,
        message: &str,
    ) -> Duration {
        append_line(
            &fixture.root.path.join("p/parent.jsonl"),
            &opus_line("2026-11-25T10:04:30.000Z", message, "end_turn"),
        );
        let sent = Instant::now();
        events
            .send(changed(vec![fixture.root.path.join("p/parent.jsonl")]))
            .unwrap();
        let _ = next_snapshot(snapshots, Duration::from_secs(6));
        sent.elapsed()
    }

    #[test]
    fn a_late_link_folds_the_child_when_the_t3_file_already_exists() {
        let (fixture, connection) = linked_source_without_the_child("t3-late-existing");
        let db = crate::t3_source::fixtures::create_t3_db(&fixture.t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            1
        );
        add_the_child(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();
        assert_eq!(
            next_snapshot(&snapshots, Duration::from_secs(2)).rows.len(),
            2
        );

        link_qwen_to_parent_in(&db);
        second_child_answer(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();

        let next = next_snapshot(&snapshots, Duration::from_secs(2));
        drop(events);
        handle.join().expect("the loop thread ends");
        assert_eq!(next.rows.len(), 1, "{:?}", rows_by_cost(&next));
    }

    #[test]
    fn a_linked_child_stops_t3_reads_at_once() {
        let (fixture, connection) = linked_source_without_the_child("t3-linked-stops");
        let t3 = rollback_journal_t3(&fixture.t3);
        link_qwen_to_parent_in(&t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        let _ = next_snapshot(&snapshots, Duration::from_secs(2));
        add_the_child(&connection);
        events.send(DataEvent::OpenCodeChanged).unwrap();
        let folded = next_snapshot(&snapshots, Duration::from_secs(2));
        assert_eq!(folded.rows.len(), 1, "{:?}", rows_by_cost(&folded));

        lock_exclusively(&t3);
        let next = timed_parent_update(&fixture, &events, &snapshots, "msg_after_link");
        t3.execute_batch("rollback").unwrap();
        drop(events);
        handle.join().expect("the loop thread ends");
        assert!(next < Duration::from_millis(500), "{next:?}");
    }

    #[test]
    fn a_locked_t3_costs_one_busy_wait_not_one_per_update() {
        let (fixture, connection) = linked_source_without_the_child("t3-locked-once");
        let t3 = rollback_journal_t3(&fixture.t3);
        let mut source = linked_source(&fixture);
        source.cold_scan().expect("the scan succeeds");
        let (events, snapshots, handle) = spawn_loop(source, loop_timings(20, 60_000));
        let _ = next_snapshot(&snapshots, Duration::from_secs(2));
        lock_exclusively(&t3);

        add_the_child(&connection);
        let appeared = Instant::now();
        events.send(DataEvent::OpenCodeChanged).unwrap();
        let _ = next_snapshot(&snapshots, Duration::from_secs(6));
        let first = appeared.elapsed();
        let later = timed_parent_update(&fixture, &events, &snapshots, "msg_later");

        t3.execute_batch("rollback").unwrap();
        drop(events);
        handle.join().expect("the loop thread ends");
        assert!(first >= Duration::from_millis(900), "{first:?}");
        assert!(later < Duration::from_millis(500), "{later:?}");
    }

    const CHECKPOINT_MODES: [&str; 5] = [
        "",
        "pragma wal_checkpoint(PASSIVE)",
        "pragma wal_checkpoint(FULL)",
        "pragma wal_checkpoint(RESTART)",
        "pragma wal_checkpoint(TRUNCATE)",
    ];

    fn numbered_answer(connection: &rusqlite::Connection, session: &str, n: i64) {
        let created = ms("2026-11-25T10:03:00Z") + n * 10;
        crate::opencode_source::fixtures::insert_answer(
            connection,
            &format!("n_{session}_{n:06}"),
            session,
            "assistant",
            created,
            created + 5,
            &crate::opencode_source::fixtures::answer_data(
                created,
                Some(created + 5),
                "claude-opus-5-5",
                1_000_000,
                0,
            ),
        );
    }

    fn run_checkpoint(connection: &rusqlite::Connection, sql: &str) {
        if sql.is_empty() {
            return;
        }
        connection
            .query_row(sql, [], |_| Ok(()))
            .expect("the checkpoint runs");
    }

    fn polls_until_today(source: &mut DataSource<Utc>, expected: f64, limit: usize) -> bool {
        let timings = poll_timings(50);
        for _ in 0..limit {
            poll_opencode(source, timings);
            if within(source.snapshot().today_usd, expected) {
                return true;
            }
        }
        false
    }

    #[test]
    fn every_opencode_commit_is_noticed_through_every_checkpoint_mode() {
        let root = TempRoot::new("opencode-poll-checkpoints");
        let db = opencode_db_in(&root);
        let writer = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        crate::opencode_source::fixtures::insert_session(
            &writer,
            "s1",
            ms("2026-11-25T10:02:00Z"),
            None,
            ms("2026-11-25T10:02:00Z"),
        );
        let checkpointer = rusqlite::Connection::open(&db).expect("a third connection opens");
        let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
        source.cold_scan().expect("the scan succeeds");
        let base = source.snapshot().today_usd;
        let mut missed = Vec::new();
        for n in 0..60_i64 {
            let mode = CHECKPOINT_MODES[(n as usize / 2) % CHECKPOINT_MODES.len()];
            let before_write = n % 2 == 0;
            if before_write {
                run_checkpoint(&checkpointer, mode);
            }
            numbered_answer(&writer, "s1", n);
            if !before_write {
                run_checkpoint(&checkpointer, mode);
            }
            let expected = base + 4.0 * (n + 1) as f64;
            if !polls_until_today(&mut source, expected, 3) {
                missed.push((n, mode, before_write));
            }
        }
        assert!(
            missed.is_empty(),
            "commits not noticed within 3 polls: {missed:?}"
        );
    }

    fn many_finished_opencode_sessions(writer: &rusqlite::Connection) {
        writer.execute_batch("begin").expect("the batch starts");
        for session in 0..50_i64 {
            let id = format!("s{session}");
            crate::opencode_source::fixtures::insert_session(
                writer,
                &id,
                ms("2026-11-25T10:00:00Z"),
                Some(ms("2026-11-25T10:01:00Z")),
                ms("2026-11-25T10:01:00Z"),
            );
            for answer in 0..1_000_i64 {
                crate::opencode_source::fixtures::insert_answer(
                    writer,
                    &format!("m{session}_{answer:04}"),
                    &id,
                    "assistant",
                    ms("2026-11-25T10:00:00Z"),
                    ms("2026-11-25T10:00:30Z"),
                    &crate::opencode_source::fixtures::answer_data(
                        ms("2026-11-25T10:00:00Z"),
                        Some(ms("2026-11-25T10:00:30Z")),
                        "claude-opus-5-5",
                        1,
                        0,
                    ),
                );
            }
        }
        writer.execute_batch("commit").expect("the batch commits");
    }

    #[test]
    fn a_commit_landing_during_an_opencode_read_is_picked_up_by_the_next_poll() {
        let root = TempRoot::new("opencode-poll-mid-read");
        let db = opencode_db_in(&root);
        let writer = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        many_finished_opencode_sessions(&writer);
        let mut landed_inside_a_read = 0;
        let mut missed = Vec::new();
        for attempt in 0..5_i64 {
            let mut source = opencode_source(&root, &db, "2026-11-25T10:05:00Z");
            let late_db = db.clone();
            let (go, gate) = mpsc::channel::<()>();
            let late = thread::spawn(move || {
                let late_writer =
                    rusqlite::Connection::open(&late_db).expect("the late writer opens");
                gate.recv().expect("the read starts");
                thread::sleep(Duration::from_millis(40));
                numbered_answer(&late_writer, "s0", 1_000 + attempt);
                Instant::now()
            });
            go.send(()).unwrap();
            source.cold_scan().expect("the scan succeeds");
            let read_end = Instant::now();
            let committed = late.join().expect("the late writer ends");
            if committed < read_end {
                landed_inside_a_read += 1;
            }
            poll_opencode(&mut source, poll_timings(50));
            let week = source.snapshot().week_usd;
            if week < 4.0 * (attempt + 1) as f64 - 0.01 {
                missed.push((attempt, week));
            }
        }
        assert!(
            landed_inside_a_read > 0,
            "no commit landed inside a read, the test proves nothing"
        );
        assert!(
            missed.is_empty(),
            "a commit made during a read was not picked up by the next poll: {missed:?}"
        );
    }

    #[test]
    fn a_late_t3_link_folds_on_a_poll_of_an_unchanged_opencode_database() {
        use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
        let root = TempRoot::new("opencode-poll-late-link");
        root.write(
            "p/parent.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_p", "tool_use")
            ),
            None,
        );
        let db = opencode_db_in(&root);
        let writer = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let t3_path = root.path.join("statev2.sqlite");
        let t3 = create_t3_db(&t3_path);
        let mut source =
            opencode_source(&root, &db, "2026-11-25T10:05:00Z").with_t3(t3_path.clone());
        source.cold_scan().expect("the scan succeeds");
        let timings = poll_timings(50);
        crate::opencode_source::fixtures::insert_session(
            &writer,
            "ses_kid",
            ms("2026-11-25T10:04:00Z"),
            None,
            ms("2026-11-25T10:04:00Z"),
        );
        numbered_answer(&writer, "ses_kid", 0);
        poll_opencode(&mut source, timings);
        assert_eq!(source.snapshot().rows.len(), 2);
        insert_link(
            &t3,
            &Thread {
                thread: "t-parent",
                provider: "claudeAgent",
                native_id: Some("parent"),
            },
            &Thread {
                thread: "t-kid",
                provider: "opencode",
                native_id: Some("ses_kid"),
            },
            "2026-11-25T10:04:00.000Z",
        );
        assert!(source.opencode_unchanged());

        poll_opencode(&mut source, timings);

        let snapshot = source.snapshot();
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].children.len(), 1, "{:?}", snapshot.rows[0]);
    }

    #[test]
    fn a_quiet_opencode_poll_publishes_nothing_until_something_is_read() {
        let root = TempRoot::new("opencode-poll-no-rebuild");
        root.write(
            "p/s1.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_a", "tool_use")
            ),
            None,
        );
        let db = opencode_db_in(&root);
        let writer = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        crate::opencode_source::fixtures::insert_session(
            &writer,
            "s1",
            ms("2026-11-25T10:02:00Z"),
            Some(ms("2026-11-25T10:02:30Z")),
            ms("2026-11-25T10:02:30Z"),
        );
        let (seconds, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root.source(clock).with_opencode(db.clone());
        source.cold_scan().expect("the scan succeeds");
        let timings = LoopTimings {
            idle_rebuild: Duration::from_secs(3_600),
            ..poll_timings(50)
        };
        let (events, snapshots, handle) = spawn_loop(source, timings);
        let initial = next_snapshot(&snapshots, Duration::from_secs(2));
        assert!(
            initial.rows.iter().any(|row| row.running_since.is_some()),
            "{:?}",
            initial.rows
        );

        seconds.store(utc("2026-11-25T10:20:00Z").timestamp(), Ordering::SeqCst);
        expect_no_snapshot(&snapshots, Duration::from_millis(1_000));

        seconds.store(utc("2026-11-25T10:05:00Z").timestamp(), Ordering::SeqCst);
        numbered_answer(&writer, "s1", 0);
        let wanted = initial.today_usd + 4.0;
        let started = Instant::now();
        let mut read = None;
        while read.is_none() && started.elapsed() < Duration::from_secs(4) {
            if let Ok(snapshot) = snapshots.recv_timeout(Duration::from_millis(50))
                && within(snapshot.today_usd, wanted)
            {
                read = Some(snapshot);
            }
        }
        drop(events);
        handle.join().expect("the loop thread ends");
        assert!(
            read.is_some(),
            "the answer written after the quiet window never reached the island within four seconds: \
             initial {initial:?}"
        );
    }

    #[test]
    fn a_late_t3_link_read_by_a_quiet_poll_reaches_the_island() {
        use crate::opencode_source::fixtures::{
            answer_data, create_fixture_db, insert_answer, insert_session,
        };
        use crate::t3_source::fixtures::{Thread, create_t3_db, insert_link};
        let root = TempRoot::new("late-link-published");
        root.write(
            "p/parent.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_p", "tool_use")
            ),
            None,
        );
        let db = opencode_db_in(&root);
        let writer = create_fixture_db(&db, false);
        let t3_path = root.path.join("statev2.sqlite");
        let t3 = create_t3_db(&t3_path);
        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut source = root
            .source(clock)
            .with_opencode(db.clone())
            .with_t3(t3_path.clone());
        source.cold_scan().expect("the scan succeeds");
        let timings = LoopTimings {
            batch: Duration::from_millis(20),
            idle_rebuild: Duration::from_millis(10_000),
            opencode_poll: Duration::from_millis(50),
            link_wait: Duration::from_millis(5_000),
        };
        let (events, snapshots, handle) = spawn_loop(source, timings);
        let _ = next_snapshot(&snapshots, Duration::from_secs(2));
        insert_session(
            &writer,
            "ses_kid",
            ms("2026-11-25T10:04:00Z"),
            None,
            ms("2026-11-25T10:04:00Z"),
        );
        let at = ms("2026-11-25T10:04:30Z");
        insert_answer(
            &writer,
            "m_kid",
            "ses_kid",
            "assistant",
            at,
            at + 5,
            &answer_data(at, None, "claude-opus-5-5", 1_000, 0),
        );
        let mut two_rows = false;
        let read = Instant::now();
        while read.elapsed() < Duration::from_secs(3) && !two_rows {
            if let Ok(snapshot) = snapshots.recv_timeout(Duration::from_millis(20)) {
                two_rows = snapshot.rows.len() == 2;
            }
        }
        assert!(
            two_rows,
            "the new OpenCode session never showed as its own row"
        );
        insert_link(
            &t3,
            &Thread {
                thread: "t-parent",
                provider: "claudeAgent",
                native_id: Some("parent"),
            },
            &Thread {
                thread: "t-kid",
                provider: "opencode",
                native_id: Some("ses_kid"),
            },
            "2026-11-25T10:04:00.000Z",
        );
        let linked = Instant::now();
        let mut folded = None;
        while linked.elapsed() < Duration::from_secs(4) && folded.is_none() {
            if let Ok(snapshot) = snapshots.recv_timeout(Duration::from_millis(20))
                && snapshot.rows.len() == 1
            {
                folded = Some(linked.elapsed());
            }
        }
        drop(events);
        handle.join().expect("the loop thread ends");
        assert!(
            folded.is_some_and(|after| after < Duration::from_secs(1)),
            "a late T3 link read by a quiet poll stayed off the island until the tick: {folded:?}"
        );
    }

    pub(super) fn preseeded_ledger(now: DateTime<Utc>, skip: &[NaiveDate]) -> Ledger {
        let prices = PriceTable::embedded();
        let mut ledger = Ledger::new(prices.tiers(), Vec::new());
        let week_start_day = week_start(now, &Utc).with_timezone(&Utc).date_naive();
        let mut date = now
            .date_naive()
            .checked_sub_days(Days::new(LEDGER_MONTH_BACKFILL - 1))
            .expect("test dates stay inside the chrono range");
        while date < week_start_day {
            if !skip.contains(&date) {
                let (start, end) = day_bounds(date, &Utc);
                ledger.insert(
                    date,
                    LedgerDay {
                        start,
                        end,
                        rows: Vec::new(),
                        claude_absent: false,
                    },
                );
            }
            date = date
                .checked_add_days(Days::new(1))
                .expect("test dates stay inside the chrono range");
        }
        ledger
    }

    const LEDGER_MONTH_BACKFILL: u64 = 30;

    pub(super) fn dated_session(day: &str, message_id: &str) -> String {
        format!(
            "{}\n{}",
            prompt(&format!("{day}T10:00:00.000Z")),
            opus_line(&format!("{day}T10:01:00.000Z"), message_id, "end_turn")
        )
    }

    pub(super) fn next_matching_snapshot(
        rx: &Receiver<IslandSnapshot>,
        wait: Duration,
        wanted: impl Fn(&IslandSnapshot) -> bool,
    ) -> IslandSnapshot {
        let deadline = Instant::now() + wait;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let snapshot = rx
                .recv_timeout(remaining)
                .expect("a matching snapshot arrives in time");
            if wanted(&snapshot) {
                return snapshot;
            }
        }
    }

    pub(super) fn filled_ledger<Tz: TimeZone>(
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
                ledger.insert(
                    date,
                    LedgerDay {
                        start,
                        end,
                        rows: Vec::new(),
                        claude_absent: false,
                    },
                );
            }
            date = date.succ_opt().expect("a next day");
        }
        ledger
    }

    pub(super) fn day_of(instant: &str) -> NaiveDate {
        utc(instant).date_naive()
    }

    pub(super) fn month_truth<Tz: TimeZone>(
        root: &Path,
        db: Option<&Path>,
        tz: &Tz,
        now: DateTime<Utc>,
    ) -> f64 {
        let today = now.with_timezone(tz).date_naive();
        let first = today - TimeDelta::days(29);
        let (start, _) = day_bounds(first, tz);
        let mut store = SessionStore::new(root.to_path_buf(), Vec::new());
        for path in cold_scan_paths(root, SystemTime::UNIX_EPOCH).expect("the fixture root exists")
        {
            let _ = store.ingest(&path);
        }
        let mut opencode = OpenCodeStore::default();
        if let Some(db) = db {
            let rows = OpenCodeReader::new(db.to_path_buf(), start)
                .read_week(start)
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

    pub(super) fn streaming(name: &str, last_line: &str, captured: &str) {
        let root = TempRoot::new(name);
        let path = root.path.join("p/s.jsonl");
        root.write(
            "p/s.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-29T23:59:00.000Z"),
                assistant(
                    "2026-11-29T23:59:30.000Z",
                    "msg_s",
                    "claude-opus-5-5",
                    "",
                    1_000_000,
                    10
                )
            ),
            Some(epoch("2026-11-29T23:59:30Z")),
        );
        let evening = utc("2026-11-29T23:59:40Z");
        let (seconds, clock) = movable_clock(evening);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-23T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(evening, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let finish = |source: &mut DataSource<Utc>| {
            append_line(
                &path,
                &assistant(
                    last_line,
                    "msg_s",
                    "claude-opus-5-5",
                    "end_turn",
                    1_000_000,
                    200_000,
                ),
            );
            source.ingest_changed(vec![path.clone()]);
        };
        let early = last_line < captured;
        if early {
            finish(&mut source);
        }
        seconds.store(utc(captured).timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        if !early {
            finish(&mut source);
        }
        let now = utc("2026-11-30T00:35:00Z");
        seconds.store(now.timestamp(), Ordering::SeqCst);
        source.maintain_ledger();

        let expected = month_truth(&root.path, None, &Utc, now);
        let month = source.snapshot().month_usd.expect("the month is known");
        assert!(
            within(month, expected),
            "Sunday was frozen while its last answer was still streaming: month {month} vs truth {expected}"
        );
    }

    pub(super) fn far_day() -> NaiveDate {
        day_of("2026-11-22T00:00:00Z")
    }
}
