use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

use chrono::{DateTime, NaiveDate, TimeDelta, TimeZone, Utc};
use notify::Watcher;

use magic_island_core::island::{
    IslandSnapshot, LEDGER_GRACE_SECONDS, LEDGER_MONTH_DAYS, LedgerSyncPlan, Memory, SessionLink,
    build_snapshot, fill_month, ledger_sync_plan, week_start,
};
use magic_island_core::ledger::{Ledger, LedgerDay, day_bounds, summarize_day};
use magic_island_core::limits::LimitWindow;
use magic_island_core::opencode::OpenCodeStore;
use magic_island_core::pricing::{ModelPrice, PriceTable};
use magic_island_core::scan::{cold_scan_paths, ingest_order};
use magic_island_core::session::{Provider, Session};
use magic_island_core::settings::{
    Choice, ISLAND_SPEED_DEFAULT, IslandSpeedMode, ROW_SPEED_DEFAULT, Settings, SpeedWindow,
    SpeedWindows,
};
use magic_island_core::store::SessionStore;
use magic_island_core::usage::{UsagePeriod, UsageReport, usage_report};

use crate::opencode_source::{ChangeStamp, OpenCodeReader, change_stamp, is_opencode_change};
use crate::t3_source::read_links;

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

#[derive(Clone, Debug)]
pub struct SpeedWindowSwitches {
    island: Arc<AtomicU8>,
    row: Arc<AtomicU8>,
    mode: Arc<AtomicU8>,
    shown: Arc<AtomicBool>,
}

impl SpeedWindowSwitches {
    pub fn new(island: SpeedWindow, row: SpeedWindow) -> SpeedWindowSwitches {
        SpeedWindowSwitches {
            island: Arc::new(AtomicU8::new(island.index())),
            row: Arc::new(AtomicU8::new(row.index())),
            mode: Arc::new(AtomicU8::new(IslandSpeedMode::default().index())),
            shown: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn from_settings(settings: &Settings) -> SpeedWindowSwitches {
        SpeedWindowSwitches {
            island: Arc::new(AtomicU8::new(settings.island_speed_window.index())),
            row: Arc::new(AtomicU8::new(settings.row_speed_window.index())),
            mode: Arc::new(AtomicU8::new(settings.island_speed_mode.index())),
            shown: Arc::new(AtomicBool::new(settings.show_speed)),
        }
    }

    pub fn island(&self) -> SpeedWindow {
        SpeedWindow::from_index_or(self.island.load(Ordering::Relaxed), ISLAND_SPEED_DEFAULT)
    }

    pub fn row(&self) -> SpeedWindow {
        SpeedWindow::from_index_or(self.row.load(Ordering::Relaxed), ROW_SPEED_DEFAULT)
    }

    pub fn mode(&self) -> IslandSpeedMode {
        IslandSpeedMode::from_index(self.mode.load(Ordering::Relaxed))
    }

    pub fn set_mode(&self, mode: IslandSpeedMode) {
        self.mode.store(mode.index(), Ordering::Relaxed);
    }

    pub fn set_island(&self, window: SpeedWindow) {
        self.island.store(window.index(), Ordering::Relaxed);
    }

    pub fn set_row(&self, window: SpeedWindow) {
        self.row.store(window.index(), Ordering::Relaxed);
    }

    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.store(shown, Ordering::Relaxed);
    }

    pub fn windows(&self) -> SpeedWindows {
        SpeedWindows {
            island: self.island(),
            row: self.row(),
        }
    }
}

impl From<SpeedWindows> for SpeedWindowSwitches {
    fn from(windows: SpeedWindows) -> SpeedWindowSwitches {
        SpeedWindowSwitches::new(windows.island, windows.row)
    }
}

impl Default for SpeedWindowSwitches {
    fn default() -> SpeedWindowSwitches {
        SpeedWindowSwitches::from(SpeedWindows::default())
    }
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

    fn settle_provisional(&mut self) {
        let (Some(provisional), Some(ledger)) = (self.provisional.as_ref(), self.ledger.as_ref())
        else {
            self.provisional = None;
            return;
        };
        let (first, today) = self.month_dates((self.clock)());
        let mut kept = Ledger::new(BTreeMap::new(), Vec::new());
        for date in ledger.missing(first, today, &self.tz) {
            if let Some(day) = provisional.stored_day(date, &self.tz) {
                kept.insert(date, day.clone());
            }
        }
        self.provisional = (!kept.is_empty()).then_some(kept);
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
                    eprintln!("t3: {error}");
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

    fn note_log_read(&mut self, path: &Path, outcome: io::Result<bool>) {
        match outcome {
            Ok(_) => {
                self.failed_reads.remove(path);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.failed_reads.remove(path);
            }
            Err(_) => {
                self.failed_reads.insert(path.to_path_buf());
            }
        }
    }

    fn memory_whole(&self) -> bool {
        self.scan_whole && self.failed_reads.is_empty()
    }

    fn memory_window_start(&self) -> DateTime<Utc> {
        let now = (self.clock)();
        week_start(now - TimeDelta::seconds(LEDGER_GRACE_SECONDS), &self.tz)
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

    fn recount_ledger(&mut self) {
        let Some(stale) = self.ledger.take() else {
            return;
        };
        self.ledger = Some(stale.emptied_for(self.prices.tiers()));
        let mut provisional = self
            .provisional
            .take()
            .unwrap_or_else(|| Ledger::new(BTreeMap::new(), Vec::new()));
        provisional.absorb(stale);
        self.provisional = Some(provisional);
        self.settle_provisional();
        self.backfill_stale = self.backfill_running;
        self.backfill_retry = None;
    }

    #[cfg(test)]
    pub fn provisional_days(&self) -> usize {
        self.provisional.as_ref().map_or(0, Ledger::len)
    }

    #[cfg(test)]
    pub fn forget_old(&mut self) -> usize {
        let now = (self.clock)();
        let before = week_start(now, &self.tz);
        self.forget_before(before, now)
    }

    fn forget_before(&mut self, before: DateTime<Utc>, now: DateTime<Utc>) -> usize {
        let mut dropped = self.store.forget_inactive(before, now);
        if let Some(part) = self.opencode.as_mut() {
            dropped += part.store.forget_inactive(before, now);
        }
        dropped
    }

    pub fn maintain_ledger(&mut self) -> usize {
        self.retry_failed_reads();
        let now = (self.clock)();
        let plan = self.sync_plan(now);
        let mut changed = false;
        if let Some(plan) = plan.as_ref() {
            changed = self.capture_days(&plan.capture_dates);
        }
        let cutoff = plan
            .as_ref()
            .map_or(week_start(now, &self.tz), |plan| plan.memory_forget);
        let dropped = self.forget_before(cutoff, now);
        if let Some(plan) = plan.as_ref() {
            self.prune_ledger(plan.ledger_prune_before);
            if self.memory_since.is_some_and(|since| cutoff > since) {
                self.memory_since = Some(cutoff);
            }
        }
        changed |= dropped > 0;
        if changed {
            self.save_ledger();
        }
        dropped
    }

    fn retry_failed_reads(&mut self) {
        for path in self.failed_reads.clone() {
            let outcome = self.store.ingest(&path);
            self.note_log_read(&path, outcome);
        }
    }

    pub fn capture_ledger_days(&mut self) {
        let now = (self.clock)();
        let Some(plan) = self.sync_plan(now) else {
            return;
        };
        if self.capture_days(&plan.capture_dates) {
            self.save_ledger();
        }
    }

    fn sync_plan(&self, now: DateTime<Utc>) -> Option<LedgerSyncPlan> {
        let ledger = self.ledger.as_ref()?;
        let since = self.memory_since?;
        let running_turns = self.running_turns(now);
        Some(ledger_sync_plan(
            now,
            &self.tz,
            ledger,
            since,
            week_start(now, &self.tz),
            &running_turns,
            self.memory_whole(),
        ))
    }

    fn capture_days(&mut self, dates: &[NaiveDate]) -> bool {
        let days = self.summarize_missing(dates);
        if days.is_empty() {
            return false;
        }
        let Some(ledger) = self.ledger.as_mut() else {
            return false;
        };
        for (date, day) in days {
            ledger.insert(date, day);
        }
        self.settle_provisional();
        true
    }

    fn summarize_missing(&self, dates: &[NaiveDate]) -> Vec<(NaiveDate, LedgerDay)> {
        let Some(ledger) = self.ledger.as_ref() else {
            return Vec::new();
        };
        let claude_absent = !self.store.root().is_dir();
        let mut days = Vec::new();
        for date in dates {
            if ledger.contains_day(*date, &self.tz) {
                continue;
            }
            let (start, end) = day_bounds(*date, &self.tz);
            let mut day = summarize_day(self.sessions(), &self.prices, start, end);
            day.claude_absent = claude_absent;
            days.push((*date, day));
        }
        days
    }

    pub fn remember_ledger_days(&mut self, days: Vec<(NaiveDate, LedgerDay)>) -> bool {
        if self.ledger.is_none() {
            return false;
        }
        let prune = self.retention_date();
        let changed = {
            let Some(ledger) = self.ledger.as_mut() else {
                return false;
            };
            let tz = &self.tz;
            let mut changed = false;
            for (date, day) in days {
                if ledger.contains_day(date, tz) {
                    continue;
                }
                if day.claude_absent && self.store.root().is_dir() {
                    continue;
                }
                ledger.insert(date, day);
                changed = true;
            }
            if changed {
                ledger.prune_before(prune);
            }
            changed
        };
        if changed {
            self.settle_provisional();
            self.save_ledger();
        }
        changed
    }

    pub fn finish_ledger_backfill(&mut self, days: Vec<(NaiveDate, LedgerDay)>) -> bool {
        self.backfill_running = false;
        self.backfill_join = None;
        if std::mem::take(&mut self.backfill_stale) {
            self.backfill_retry = None;
            return false;
        }
        self.backfill_retry = Some(Instant::now() + LEDGER_BACKFILL_RETRY);
        self.remember_ledger_days(days)
    }

    fn retention_date(&self) -> NaiveDate {
        let now = (self.clock)();
        let today = now.with_timezone(&self.tz).date_naive();
        today
            .checked_sub_days(chrono::Days::new(LEDGER_RETENTION_DAYS))
            .expect("the clock stays inside the chrono range")
    }

    fn prune_ledger(&mut self, before: NaiveDate) {
        let removed = {
            let Some(ledger) = self.ledger.as_mut() else {
                return;
            };
            let kept = ledger.len();
            ledger.prune_before(before);
            ledger.len() < kept
        };
        if removed {
            self.save_ledger();
        }
    }

    fn save_ledger(&mut self) {
        if self.provisional.is_some() {
            return;
        }
        let (Some(path), Some(ledger)) = (self.ledger_path.clone(), self.ledger.as_ref()) else {
            return;
        };
        if let Err(error) = crate::config::write_atomically(&path, &ledger.to_json())
            && !self.ledger_warned
        {
            eprintln!("ledger: {error}");
            self.ledger_warned = true;
        }
    }

    pub fn start_ledger_backfill(&mut self)
    where
        Tz: Send + 'static,
        Tz::Offset: Send,
    {
        if self.backfill_running || self.backfill_retry.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let Some(sender) = self.backfill_tx.clone() else {
            return;
        };
        let Some(ledger) = self.ledger.as_ref() else {
            return;
        };
        let Some(memory_since) = self.memory_since else {
            return;
        };
        let now = (self.clock)();
        let week = week_start(now, &self.tz);
        let running_turns = self.running_turns(now);
        let plan = ledger_sync_plan(
            now,
            &self.tz,
            ledger,
            memory_since,
            week,
            &running_turns,
            self.memory_whole(),
        );
        if plan.backfill_dates.is_empty() {
            self.backfill_retry = None;
            return;
        }
        let dates = plan.backfill_dates;
        let since = day_bounds(dates[0], &self.tz).0;
        let root = self.store.root().to_path_buf();
        let filters = self.store.filters().to_vec();
        let prices = self.prices.clone();
        let db = self.opencode.as_ref().map(|part| part.db.clone());
        let tz = self.tz.clone();
        self.backfill_running = true;
        let join = std::thread::spawn(move || {
            magic_island_win::run_in_background_mode();
            let days =
                collect_backfill_days(&root, &filters, db.as_deref(), &prices, &tz, since, &dates);
            let _ = sender.send(days);
        });
        self.backfill_join = Some(join);
    }

    pub fn note_backfill_stopped(&mut self) -> bool {
        let dead = self.backfill_running
            && self
                .backfill_join
                .as_ref()
                .is_none_or(std::thread::JoinHandle::is_finished);
        if !dead {
            return false;
        }
        self.backfill_join = None;
        self.finish_ledger_backfill(Vec::new());
        true
    }

    pub fn run_ledger_backfill_sync(&mut self) {
        let (Some(ledger), Some(memory_since)) = (self.ledger.as_ref(), self.memory_since) else {
            return;
        };
        let now = (self.clock)();
        let week = week_start(now, &self.tz);
        let running_turns = self.running_turns(now);
        let plan = ledger_sync_plan(
            now,
            &self.tz,
            ledger,
            memory_since,
            week,
            &running_turns,
            self.memory_whole(),
        );
        if plan.backfill_dates.is_empty() {
            return;
        }
        let dates = plan.backfill_dates;
        let since = day_bounds(dates[0], &self.tz).0;
        let root = self.store.root().to_path_buf();
        let filters = self.store.filters().to_vec();
        let prices = self.prices.clone();
        let db = self.opencode.as_ref().map(|part| part.db.clone());
        let tz = self.tz.clone();
        let days =
            collect_backfill_days(&root, &filters, db.as_deref(), &prices, &tz, since, &dates);
        self.remember_ledger_days(days);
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
        eprintln!("opencode: {error}");
        part.warned = true;
    }
}

const LEDGER_RETENTION_DAYS: u64 = 35;
const LEDGER_BACKFILL_RETRY: Duration = Duration::from_secs(3600);
const BACKFILL_POLL: Duration = Duration::from_millis(100);
const SPEED_REBUILD: Duration = Duration::from_secs(5);

fn speed_rebuild_interval(island_window: SpeedWindow) -> Duration {
    SPEED_REBUILD.min(Duration::from_secs_f64(
        island_window.seconds() as f64 / 2.0,
    ))
}

fn collect_backfill_days<Tz: TimeZone>(
    root: &Path,
    filters: &[String],
    db: Option<&Path>,
    prices: &PriceTable,
    tz: &Tz,
    since: DateTime<Utc>,
    dates: &[NaiveDate],
) -> Vec<(NaiveDate, LedgerDay)> {
    let mut store = SessionStore::new(root.to_path_buf(), filters.to_vec());
    let mut claude_absent = false;
    let paths = match cold_scan_paths(root, SystemTime::from(since)) {
        Ok(paths) => paths,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            claude_absent = true;
            Vec::new()
        }
        Err(error) => {
            eprintln!("ledger backfill: {error}");
            return Vec::new();
        }
    };
    for path in &paths {
        if let Err(error) = store.ingest(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("ledger backfill: {error}");
            return Vec::new();
        }
    }
    let mut opencode = OpenCodeStore::default();
    if let Some(db) = db.filter(|db| db.is_file()) {
        match OpenCodeReader::new(db.to_path_buf(), since).read_week(since) {
            Ok(rows) => {
                for row in rows.sessions {
                    opencode.apply_session(row);
                }
                for row in rows.answers {
                    opencode.apply_answer(row);
                }
            }
            Err(error) => {
                eprintln!("ledger backfill: {error}");
                return Vec::new();
            }
        }
    }
    dates
        .iter()
        .map(|date| {
            let (start, end) = day_bounds(*date, tz);
            let sessions = store.sessions().chain(opencode.sessions());
            let mut day = summarize_day(sessions, prices, start, end);
            day.claude_absent = claude_absent;
            (*date, day)
        })
        .collect()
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
            eprintln!("watching opencode db failed: {}: {error}", db.display());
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
            eprintln!("logs folder gone: {}", self.root.display());
            self.watcher = None;
            self.birth = None;
        }
        if self.watcher.is_none() && self.root.is_dir() {
            self.watcher = attach_watcher(&self.root, self.sender.clone());
            self.birth = self.watcher.as_ref().and_then(|_| folder_birth(&self.root));
            if self.watcher.is_some() {
                eprintln!("{}", cold_scan_message(&self.root, &source.cold_scan()));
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
    eprintln!("{}", cold_scan_message(&root, &source.cold_scan()));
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
    use magic_island_core::settings::{LimitRingMode, OuterRing};
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::time::UNIX_EPOCH;

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("magic-island-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempRoot { path }
        }

        fn missing(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("magic-island-data-{name}-{}", std::process::id()));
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
    fn forget_old_drops_past_week_sessions_and_keeps_the_current_row() {
        let root = TempRoot::new("forget-old");
        let old = format!(
            "{}\n{}",
            prompt("2026-11-20T10:00:00.000Z"),
            opus_line("2026-11-20T10:01:00.000Z", "msg_old", "end_turn")
        );
        let current = format!(
            "{}\n{}",
            prompt("2026-11-25T06:00:00.000Z"),
            opus_line("2026-11-25T06:05:00.000Z", "msg_now", "end_turn")
        );
        root.write("p/old.jsonl", &old, None);
        root.write("p/current.jsonl", &current, None);
        let (_, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock);
        source.cold_scan().expect("scan succeeds");

        let before = source.snapshot();
        assert!(within(before.today_usd, 4.0), "{:?}", before.today_usd);
        assert_eq!(before.rows.len(), 1);

        assert_eq!(source.forget_old(), 1);

        let after = source.snapshot();
        assert_eq!(after.rows, before.rows);
        assert!(within(after.today_usd, before.today_usd));
        assert!(within(after.week_usd, before.week_usd));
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

    fn ms(instant: &str) -> i64 {
        utc(instant).timestamp_millis()
    }

    fn opencode_db_in(root: &TempRoot) -> PathBuf {
        root.path.join("opencode.db")
    }

    fn opencode_source(root: &TempRoot, db: &Path, instant: &str) -> DataSource<Utc> {
        let (_, clock) = movable_clock(utc(instant));
        root.source(clock).with_opencode(db.to_path_buf())
    }

    fn completed_opus_answer(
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
    fn the_cost_of_an_opencode_row_does_not_depend_on_when_the_island_started() {
        let root = TempRoot::new("opencode-uptime");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "long",
            ms("2026-11-29T23:50:00Z"),
            None,
            ms("2026-11-29T23:55:00Z"),
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 4.0,
                input: 1_000_000,
                output: 0,
                reasoning: 0,
                cache_read: 0,
                cache_write: 0,
                model: Some(r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#),
            },
        );
        completed_opus_answer(
            &connection,
            "sunday",
            "long",
            "2026-11-29T23:55:00Z",
            "2026-11-29T23:55:00Z",
        );

        let (seconds, clock) = movable_clock(utc("2026-11-29T23:56:00Z"));
        let mut since_sunday = root.source(clock).with_opencode(db.clone());
        since_sunday.cold_scan().expect("the scan succeeds");
        seconds.store(utc("2026-11-30T00:01:00Z").timestamp(), Ordering::SeqCst);
        since_sunday.forget_old();
        connection
            .execute(
                "update session_v2 set time_updated = ?1, cost = 8.0 where id = 'long'",
                rusqlite::params![ms("2026-11-30T00:03:00Z")],
            )
            .expect("the session updates on Monday");
        completed_opus_answer(
            &connection,
            "monday",
            "long",
            "2026-11-30T00:03:00Z",
            "2026-11-30T00:03:00Z",
        );
        seconds.store(utc("2026-11-30T00:05:00Z").timestamp(), Ordering::SeqCst);
        since_sunday.read_opencode(OpencodeRead::New);

        let (_, clock) = movable_clock(utc("2026-11-30T00:05:00Z"));
        let mut since_monday = root.source(clock).with_opencode(db.clone());
        since_monday.cold_scan().expect("the scan succeeds");

        let row_cost = |source: &DataSource<Utc>| {
            source
                .snapshot()
                .rows
                .iter()
                .find(|row| row.provider == Provider::OpenCode)
                .expect("the opencode session shows up")
                .cost_usd
        };
        assert!(
            within(row_cost(&since_monday), 8.0),
            "an island started on Monday must show the whole session, Sunday answers included: {:?}",
            row_cost(&since_monday)
        );
        assert!(
            within(row_cost(&since_sunday), row_cost(&since_monday)),
            "one running session costs {:?} for the island that ran over midnight and {:?} for one restarted on Monday",
            row_cost(&since_sunday),
            row_cost(&since_monday)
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
    fn forget_old_drops_an_idle_opencode_session_and_keeps_a_running_one() {
        let root = TempRoot::new("opencode-forget");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "idle",
            ms("2026-11-25T05:00:00Z"),
            Some(ms("2026-11-25T05:05:00Z")),
            ms("2026-11-25T05:05:00Z"),
        );
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "live",
            ms("2026-11-30T11:55:00Z"),
            None,
            ms("2026-11-30T11:56:00Z"),
        );
        drop(connection);
        let (seconds, clock) = movable_clock(utc("2026-11-25T06:20:00Z"));
        let mut source = root.source(clock).with_opencode(db);
        source.cold_scan().expect("the scan succeeds");
        let before = source.snapshot();
        assert_eq!(before.rows.len(), 2, "{:?}", before.rows);

        seconds.store(utc("2026-11-30T12:00:00Z").timestamp(), Ordering::SeqCst);
        assert_eq!(source.forget_old(), 1);

        let after = source.snapshot();
        assert_eq!(after.rows.len(), 1, "{:?}", after.rows);
        assert_eq!(
            after.rows[0].running_since,
            Some(utc("2026-11-30T11:55:00Z")),
            "the running session must survive the sweep"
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

    fn k5d_answer(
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

    #[test]
    fn an_unpriced_session_over_the_week_rollover_shows_what_a_restart_shows() {
        let root = TempRoot::new("rollover-unpriced");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "s",
            ms("2026-11-20T10:00:00Z"),
            Some(ms("2026-11-20T10:01:00Z")),
            ms("2026-11-20T10:01:00Z"),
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
        completed_opus_answer(
            &connection,
            "old",
            "s",
            "2026-11-20T10:00:00Z",
            "2026-11-20T10:01:00Z",
        );
        let (seconds, clock) = movable_clock(utc("2026-11-20T10:05:00Z"));
        let mut running = root.source(clock).with_opencode(db.clone());
        running.cold_scan().expect("the scan succeeds");

        completed_opus_answer(
            &connection,
            "new",
            "s",
            "2026-11-25T10:00:00Z",
            "2026-11-25T10:01:00Z",
        );
        connection
            .execute(
                "update session_v2 set time_busy = ?1, time_idle = ?2, time_updated = ?2 where id = 's'",
                rusqlite::params![ms("2026-11-25T10:00:00Z"), ms("2026-11-25T10:01:00Z")],
            )
            .expect("the session resumes");
        seconds.store(utc("2026-11-25T10:05:00Z").timestamp(), Ordering::SeqCst);
        running.forget_old();
        running.read_opencode(OpencodeRead::New);

        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut restarted = root.source(clock).with_opencode(db);
        restarted.cold_scan().expect("the restart reads");

        assert!(
            within(k5d_row_cost(&restarted), 4.0),
            "{:?}",
            k5d_row_cost(&restarted)
        );
        assert!(
            within(k5d_row_cost(&running), k5d_row_cost(&restarted)),
            "OpenCode did not price the session: the running island shows {:?}, a restart shows {:?}",
            k5d_row_cost(&running),
            k5d_row_cost(&restarted)
        );
    }

    fn k5d_row_cost(source: &DataSource<Utc>) -> f64 {
        source
            .snapshot()
            .rows
            .iter()
            .filter(|row| row.provider == Provider::OpenCode)
            .map(|row| row.cost_usd)
            .sum()
    }

    fn k5d_opus() -> &'static str {
        r#"{"id":"claude-opus-5-5","providerID":"anthropic"}"#
    }

    #[test]
    fn a_second_week_read_after_the_rollover_counts_last_week_once() {
        let root = TempRoot::new("k5d-second-read");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let sunday = ms("2026-11-29T10:00:00Z");
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "long",
            sunday,
            Some(sunday + 1_000),
            sunday + 1_000,
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 4.0,
                input: 1_000_000,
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
            "sun",
            "long",
            "assistant",
            sunday,
            sunday,
            &k5d_answer(sunday, Some(sunday), k5d_opus(), million, "0"),
        );

        let (seconds, clock) = movable_clock(utc("2026-11-29T12:00:00Z"));
        let mut source = root.source(clock).with_opencode(db.clone());
        source.cold_scan().expect("the Sunday scan reads");
        let sunday_row = k5d_row_cost(&source);
        assert!(within(sunday_row, 4.0), "Sunday row: {sunday_row:?}");

        let monday = ms("2026-11-30T08:00:00Z");
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "mon",
            "long",
            "assistant",
            monday,
            monday,
            &k5d_answer(monday, Some(monday), k5d_opus(), million, "0"),
        );
        connection
            .execute(
                "update session_v2 set time_busy = ?1, time_idle = ?2, time_updated = ?2, \
                 cost = 8.0 where id = 'long'",
                rusqlite::params![monday, monday + 1_000],
            )
            .expect("the session runs on Monday");
        seconds.store(utc("2026-11-30T09:00:00Z").timestamp(), Ordering::SeqCst);
        source.forget_old();
        source.read_opencode(OpencodeRead::New);
        let monday_row = k5d_row_cost(&source);
        assert!(within(monday_row, 8.0), "Monday row: {monday_row:?}");

        source.cold_scan().expect("the logs folder came back");
        let after_second_scan = k5d_row_cost(&source);
        let week = source.snapshot().week_usd;

        let (_, clock) = movable_clock(utc("2026-11-30T09:00:00Z"));
        let mut restarted = root.source(clock).with_opencode(db.clone());
        restarted.cold_scan().expect("the restart reads");
        let restarted_row = k5d_row_cost(&restarted);
        eprintln!(
            "k5d second week read: Sunday ${sunday_row:.2}, Monday ${monday_row:.2}, after a second cold scan ${after_second_scan:.2} (week ${week:.2}), restart ${restarted_row:.2}"
        );
        assert!(
            (after_second_scan - restarted_row).abs() < 1e-6,
            "the logs folder came back on Monday and the cold scan ran again: row ${after_second_scan:.2}, the same data after a restart ${restarted_row:.2}"
        );
        assert!(
            within(after_second_scan, 8.0),
            "row after rollover: {after_second_scan:?}"
        );
        assert!(
            within(week, 4.0),
            "the week must count only this week's stored answers, last week once: {week:?}"
        );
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
    fn an_old_session_resumed_mid_week_costs_the_same_running_and_restarted() {
        let root = TempRoot::new("k5d-resumed");
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        let october = ms("2026-10-10T10:00:00Z");
        crate::opencode_source::fixtures::insert_session_with_totals(
            &connection,
            "old",
            october,
            Some(october + 1_000),
            october + 1_000,
            &crate::opencode_source::fixtures::FixtureTotals {
                cost: 4.0,
                input: 1_000_000,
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
            "oct",
            "old",
            "assistant",
            october,
            october,
            &k5d_answer(october, Some(october), k5d_opus(), million, "0"),
        );

        let (seconds, clock) = movable_clock(utc("2026-11-25T09:00:00Z"));
        let mut running = root.source(clock).with_opencode(db.clone());
        running.cold_scan().expect("the Wednesday start reads");

        let now = ms("2026-11-25T10:00:00Z");
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "nov",
            "old",
            "assistant",
            now,
            now,
            &k5d_answer(now, Some(now), k5d_opus(), million, "0"),
        );
        connection
            .execute(
                "update session_v2 set time_busy = ?1, time_idle = ?2, time_updated = ?2, \
                 cost = 8.0 where id = 'old'",
                rusqlite::params![now, now + 1_000],
            )
            .expect("the session runs again on Wednesday");
        seconds.store(utc("2026-11-25T10:05:00Z").timestamp(), Ordering::SeqCst);
        running.forget_old();
        running.read_opencode(OpencodeRead::New);

        let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
        let mut restarted = root.source(clock).with_opencode(db);
        restarted.cold_scan().expect("the restart reads");

        let running_row = k5d_row_cost(&running);
        let restarted_row = k5d_row_cost(&restarted);
        eprintln!("k5d resumed session: running ${running_row:.2}, restarted ${restarted_row:.2}");
        assert!(
            (running_row - restarted_row).abs() < 1e-6,
            "a session from October continued on Wednesday: running ${running_row:.2}, restarted ${restarted_row:.2}"
        );
        assert!(
            within(restarted_row, 8.0),
            "the island first seeing the session on Wednesday must show the full session total: {restarted_row:?}"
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

    fn ledger_file(root: &TempRoot, name: &str) -> PathBuf {
        root.path.join(format!("{name}-days.json"))
    }

    const OLD_MODEL: &str = "claude-opus-5-5";

    fn old_rows(input: u64) -> Vec<magic_island_core::ledger::LedgerRow> {
        let tokens = magic_island_core::pricing::TokenUsage {
            input,
            ..Default::default()
        };
        vec![magic_island_core::ledger::LedgerRow {
            provider: Provider::Claude,
            model: OLD_MODEL.to_string(),
            speed: magic_island_core::pricing::Speed::Standard,
            long_context: false,
            tokens,
            unreported: tokens,
            reported_usd: 0.0,
        }]
    }

    fn outdated_ledger_file(root: &TempRoot, now: DateTime<Utc>) -> PathBuf {
        outdated_ledger_file_with(
            root,
            preseeded_ledger(now, &[]),
            &[("2026-11-22", 2_000_000), ("2026-11-20", 1_000_000)],
        )
    }

    fn outdated_ledger_file_with(
        root: &TempRoot,
        mut old: Ledger,
        days: &[(&str, u64)],
    ) -> PathBuf {
        for &(day, input) in days {
            let date = day_of(&format!("{day}T00:00:00Z"));
            let (start, end) = day_bounds(date, &Utc);
            old.insert(
                date,
                LedgerDay {
                    start,
                    end,
                    rows: old_rows(input),
                    claude_absent: false,
                },
            );
        }
        let text = old.to_json().replace(
            &format!("\"version\":{}", magic_island_core::ledger::LEDGER_VERSION),
            "\"version\":0",
        );
        let path = ledger_file(root, "outdated");
        fs::write(&path, text).expect("the old ledger file is written");
        path
    }

    const PROVISIONAL_NOW: &str = "2026-12-02T12:00:00Z";

    fn provisional_source(name: &str) -> (TempRoot, PathBuf, DataSource<Utc>) {
        let root = TempRoot::new(name);
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let ledger_path = outdated_ledger_file(&root, utc(PROVISIONAL_NOW));
        let prices = PriceTable::embedded();
        assert!(crate::config::load_ledger(&ledger_path, &prices, &[]).is_empty());
        let source = started_source(&root, &ledger_path);
        (root, ledger_path, source)
    }

    fn started_source(root: &TempRoot, ledger_path: &Path) -> DataSource<Utc> {
        let now = utc(PROVISIONAL_NOW);
        let (_, clock) = movable_clock(now);
        let prices = PriceTable::embedded();
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: Some(ledger_path.to_path_buf()),
            ledger: crate::config::load_ledger(ledger_path, &prices, &[]),
            memory_since: week_start(now, &Utc),
        });
        if let Some(provisional) = crate::config::load_provisional_ledger(ledger_path, &prices, &[])
        {
            source = source.with_provisional_ledger(provisional);
        }
        source.cold_scan().expect("the scan succeeds");
        source
    }

    fn point_usd(report: &UsageReport, day: &str) -> Option<f64> {
        let date = day_of(&format!("{day}T00:00:00Z"));
        report
            .points
            .iter()
            .find(|point| point.start_local.date() == date)
            .and_then(|point| point.providers.as_ref())
            .map(|providers| providers.iter().map(|usage| usage.usd).sum())
    }

    #[test]
    fn an_outdated_ledger_shows_its_days_until_the_rebuild_lands() {
        let (_root, _ledger_path, mut source) = provisional_source("provisional-shown");
        let month = source.snapshot().month_usd;
        assert!(
            month.is_some_and(|usd| within(usd, 12.0)),
            "the old days count for the island month: {month:?}"
        );
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(report.points.iter().all(|point| point.providers.is_some()));
        assert!(within(report.usd, 12.0), "{}", report.usd);
        assert!(point_usd(&report, "2026-11-22").is_some_and(|usd| within(usd, 8.0)));
        assert!(!report.complete, "old days are only a guess");
        assert!(report.recounting);
        assert!(source.usage_report(UsagePeriod::Days7).recounting);
        let hours = source.usage_report(UsagePeriod::Hours24);
        assert!(!hours.recounting);
        assert!(hours.complete);

        source.run_ledger_backfill_sync();

        assert_eq!(source.provisional_days(), 0, "the fresh days replace them");
        let month = source.snapshot().month_usd;
        assert!(month.is_some_and(|usd| within(usd, 4.0)), "{month:?}");
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(report.complete);
        assert!(!report.recounting);
        assert!(within(report.usd, 4.0), "{}", report.usd);
        assert!(point_usd(&report, "2026-11-22").is_some_and(|usd| within(usd, 4.0)));
        assert!(point_usd(&report, "2026-11-20").is_some_and(|usd| within(usd, 0.0)));
    }

    #[test]
    fn the_old_ledger_file_is_kept_until_the_rebuild_completes() {
        let (_root, ledger_path, mut source) = provisional_source("provisional-unsaved");
        let old_text = fs::read_to_string(&ledger_path).expect("the old ledger is on disk");
        source.capture_ledger_days();
        source.maintain_ledger();
        assert_eq!(
            fs::read_to_string(&ledger_path).expect("the ledger file stays"),
            old_text,
            "a partial rebuild never replaces the old days on disk"
        );
        assert!(source.provisional_days() > 0);

        source.run_ledger_backfill_sync();
        let written = fs::read_to_string(&ledger_path).expect("the backfill is saved");
        let saved = Ledger::from_json(&written).expect("the file parses");
        let far = saved
            .stored_day(day_of("2026-11-22T00:00:00Z"), &Utc)
            .expect("the fresh far day");
        let input: u64 = far.rows.iter().map(|row| row.tokens.input).sum();
        assert_eq!(input, 1_000_000, "the far day holds the fresh count");
    }

    #[test]
    fn a_day_of_this_week_comes_from_memory_not_from_the_old_ledger() {
        let root = TempRoot::new("provisional-memory-day");
        root.write(
            "p/near.jsonl",
            &dated_session("2026-12-01", "msg_near"),
            Some(epoch("2026-12-01T10:01:00Z")),
        );
        let ledger_path = outdated_ledger_file_with(
            &root,
            Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
            &[("2026-12-01", 5_000_000), ("2026-11-20", 1_000_000)],
        );
        let source = started_source(&root, &ledger_path);
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(
            point_usd(&report, "2026-12-01").is_some_and(|usd| within(usd, 4.0)),
            "{:?}",
            point_usd(&report, "2026-12-01")
        );
        assert!(point_usd(&report, "2026-11-20").is_some_and(|usd| within(usd, 4.0)));
    }

    #[test]
    fn old_days_outside_the_period_do_not_mark_it_recounting() {
        let root = TempRoot::new("provisional-far-only");
        let ledger_path = outdated_ledger_file_with(
            &root,
            Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
            &[("2026-11-20", 1_000_000)],
        );
        let source = started_source(&root, &ledger_path);
        assert!(source.provisional_days() > 0);
        assert!(source.usage_report(UsagePeriod::Days30).recounting);
        assert!(!source.usage_report(UsagePeriod::Days7).recounting);
    }

    fn opus_price(tier: Option<(u64, f64)>) -> BTreeMap<String, ModelPrice> {
        BTreeMap::from([(
            OLD_MODEL.to_string(),
            ModelPrice {
                input: 1.0,
                long_context: tier.map(|(above, input)| {
                    Box::new(magic_island_core::pricing::Tier {
                        above_prompt_tokens: above,
                        price: ModelPrice {
                            input,
                            ..ModelPrice::default()
                        },
                    })
                }),
                ..ModelPrice::default()
            },
        )])
    }

    #[test]
    fn a_changed_user_tier_recounts_the_stored_days_without_a_restart() {
        let root = TempRoot::new("tier-change-recount");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let now = utc(PROVISIONAL_NOW);
        let (_, clock) = movable_clock(now);
        let mut prices = PriceTable::embedded();
        prices.set_overrides(opus_price(None));
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: Ledger::new(prices.tiers(), Vec::new()),
            memory_since: week_start(now, &Utc),
        });
        source.set_price_overrides(opus_price(None));
        source.cold_scan().expect("the scan succeeds");
        source.run_ledger_backfill_sync();
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(within(report.usd, 1.0), "{}", report.usd);
        assert!(report.complete);

        source.set_price_overrides(opus_price(Some((100_000, 3.0))));
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(
            report.recounting,
            "the old days are a guess until recounted"
        );
        assert!(!report.complete);

        source.run_ledger_backfill_sync();
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(within(report.usd, 3.0), "{}", report.usd);
        assert!(!report.recounting);
        assert!(report.complete);
        let month = source.snapshot().month_usd;
        assert!(month.is_some_and(|usd| within(usd, 3.0)), "{month:?}");
    }

    #[test]
    fn a_backfill_counted_under_the_old_tier_is_dropped_and_retried() {
        let root = TempRoot::new("tier-change-in-flight");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let now = utc(PROVISIONAL_NOW);
        let (_, clock) = movable_clock(now);
        let mut old_prices = PriceTable::embedded();
        old_prices.set_overrides(opus_price(None));
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: Ledger::new(old_prices.tiers(), Vec::new()),
            memory_since: week_start(now, &Utc),
        });
        source.set_price_overrides(opus_price(None));
        source.cold_scan().expect("the scan succeeds");
        let dates = source.sync_plan(now).expect("a ledger plan").backfill_dates;
        let since = day_bounds(dates[0], &Utc).0;
        let in_flight =
            collect_backfill_days(&root.path, &[], None, &old_prices, &Utc, since, &dates);
        source.backfill_running = true;

        source.set_price_overrides(opus_price(Some((100_000, 3.0))));
        assert!(!source.finish_ledger_backfill(in_flight));
        assert!(source.backfill_retry.is_none(), "the recount starts again");

        source.run_ledger_backfill_sync();
        let report = source.usage_report(UsagePeriod::Days30);
        assert!(within(report.usd, 3.0), "{}", report.usd);
    }

    #[test]
    fn a_restart_before_the_rebuild_completes_still_shows_the_old_days() {
        let (root, ledger_path, mut source) = provisional_source("provisional-restart");
        source.capture_ledger_days();
        source.maintain_ledger();
        drop(source);

        let restarted = started_source(&root, &ledger_path);
        assert!(restarted.provisional_days() > 0);
        let report = restarted.usage_report(UsagePeriod::Days30);
        assert!(within(report.usd, 12.0), "{}", report.usd);
        assert!(report.recounting);
        let month = restarted.snapshot().month_usd;
        assert!(month.is_some_and(|usd| within(usd, 12.0)), "{month:?}");
    }

    fn preseeded_ledger(now: DateTime<Utc>, skip: &[NaiveDate]) -> Ledger {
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

    fn dated_session(day: &str, message_id: &str) -> String {
        format!(
            "{}\n{}",
            prompt(&format!("{day}T10:00:00.000Z")),
            opus_line(&format!("{day}T10:01:00.000Z"), message_id, "end_turn")
        )
    }

    fn next_matching_snapshot(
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

    #[test]
    fn the_backfill_thread_fills_the_month_and_writes_the_ledger_file() {
        let root = TempRoot::new("backfill-month");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        root.write(
            "p/near.jsonl",
            &dated_session("2026-11-29", "msg_near"),
            Some(epoch("2026-11-29T10:01:00Z")),
        );
        let ledger_path = ledger_file(&root, "backfill");
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let missing_days = [
            utc("2026-11-22T00:00:00Z").date_naive(),
            utc("2026-11-29T00:00:00Z").date_naive(),
        ];
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: Some(ledger_path.clone()),
            ledger: preseeded_ledger(now, &missing_days),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let timings = LoopTimings {
            batch: Duration::from_millis(20),
            idle_rebuild: Duration::from_millis(50),
            ..LoopTimings::default()
        };
        let (events, snapshots, handle) = spawn_loop(source, timings);

        let month = next_matching_snapshot(&snapshots, Duration::from_secs(5), |snapshot| {
            snapshot.month_usd.is_some_and(|usd| usd > 0.0)
        });
        assert!(
            within(month.month_usd.unwrap(), 8.0),
            "{:?}",
            month.month_usd
        );
        assert_eq!(
            month
                .month_models
                .iter()
                .map(|share| share.label.as_str())
                .collect::<Vec<_>>(),
            ["opus"]
        );
        assert!(within(month.month_models[0].usd, 8.0));
        assert_eq!(
            month
                .month_agents
                .iter()
                .map(|share| share.label.as_str())
                .collect::<Vec<_>>(),
            ["Claude"]
        );

        let written = fs::read_to_string(&ledger_path).expect("the ledger file was written");
        let reloaded = Ledger::from_json(&written).expect("the file parses");
        let far = utc("2026-11-22T00:00:00Z").date_naive();
        assert!(reloaded.contains_day(far, &Utc));
        assert!(within(
            reloaded.cost(
                &PriceTable::embedded(),
                far,
                far.succ_opt().expect("the next day")
            ),
            4.0
        ));
        drop(events);
        handle.join().expect("the loop thread ends");
    }

    #[test]
    fn a_second_source_shows_the_month_from_the_written_ledger_file() {
        let root = TempRoot::new("reloaded-month");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let ledger_path = ledger_file(&root, "reloaded");
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: Some(ledger_path.clone()),
            ledger: preseeded_ledger(now, &[utc("2026-11-22T00:00:00Z").date_naive()]),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        source.run_ledger_backfill_sync();
        assert!(within(source.snapshot().month_usd.unwrap(), 4.0));

        let written = fs::read_to_string(&ledger_path).expect("the ledger file was written");
        let (_, clock) = movable_clock(now);
        let mut reloaded = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: Ledger::from_json(&written).expect("the file parses"),
            memory_since: week_start(now, &Utc),
        });
        reloaded.cold_scan().expect("the scan succeeds");
        assert!(within(reloaded.snapshot().month_usd.unwrap(), 4.0));
    }

    #[test]
    fn backfill_days_never_overwrite_a_day_the_ledger_already_has() {
        let root = TempRoot::new("no-overwrite");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let now = utc("2026-12-02T12:00:00Z");
        let day = utc("2026-11-22T00:00:00Z").date_naive();
        let full = collect_backfill_days(
            &root.path,
            &[],
            None,
            &PriceTable::embedded(),
            &Utc,
            utc("2026-11-22T00:00:00Z"),
            &[day],
        );
        assert_eq!(
            full[0]
                .1
                .rows
                .iter()
                .map(|row| row.tokens.input)
                .sum::<u64>(),
            1_000_000,
            "the backfill reader must find the fixture session"
        );

        let (_, clock) = movable_clock(now);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[]),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        assert!(
            !source.remember_ledger_days(full),
            "the empty day must survive"
        );
        assert!(within(source.snapshot().month_usd.unwrap(), 0.0));
    }

    #[test]
    fn the_monday_rollover_keeps_sunday_money_in_the_month() {
        let root = TempRoot::new("rollover");
        root.write(
            "p/sun.jsonl",
            &dated_session("2026-11-29", "msg_sun"),
            Some(epoch("2026-11-29T23:59:00Z")),
        );
        let ledger_path = ledger_file(&root, "rollover");
        let evening = utc("2026-11-29T23:59:30Z");
        let (seconds, clock) = movable_clock(evening);
        let sunday = utc("2026-11-29T00:00:00Z").date_naive();
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: Some(ledger_path.clone()),
            ledger: preseeded_ledger(utc("2026-11-30T00:03:00Z"), &[sunday]),
            memory_since: week_start(evening, &Utc),
        });
        source
            .cold_scan()
            .expect("the fresh file is inside the week");

        seconds.store(utc("2026-11-30T00:01:00Z").timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let early = source.snapshot();
        assert!(
            within(early.month_usd.expect("memory still holds Sunday"), 4.0),
            "Sunday is inside the grace period and memory has not been forgotten: {:?}",
            early.month_usd
        );

        seconds.store(utc("2026-11-30T00:31:00Z").timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let snapshot = source.snapshot();
        assert!(
            within(snapshot.month_usd.unwrap(), 4.0),
            "{:?}",
            snapshot.month_usd
        );
        let written = fs::read_to_string(&ledger_path).expect("the ledger file was written");
        assert!(
            Ledger::from_json(&written)
                .expect("the file parses")
                .contains_day(sunday, &Utc)
        );
    }

    #[test]
    fn a_source_without_a_ledger_keeps_the_month_unknown() {
        let root = TempRoot::new("no-ledger");
        let (_, clock) = movable_clock(utc("2026-12-02T12:00:00Z"));
        let source = root.source(clock);
        assert_eq!(source.snapshot().month_usd, None);
    }

    fn filled_ledger<Tz: TimeZone>(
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

    fn day_of(instant: &str) -> NaiveDate {
        utc(instant).date_naive()
    }

    fn month_truth<Tz: TimeZone>(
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

    fn opencode_midnight(name: &str, finished: &str, read_at: &str) {
        let root = TempRoot::new(name);
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-29T23:00:00Z"),
            None,
            ms("2026-11-29T23:00:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-29T23:00:00Z",
            "2026-11-29T23:01:00Z",
        );
        let evening = utc("2026-11-29T23:59:00Z");
        let (seconds, clock) = movable_clock(evening);
        let mut source = root
            .source(clock)
            .with_opencode(db.clone())
            .with_ledger(LedgerConfig {
                path: None,
                ledger: filled_ledger(
                    &Utc,
                    day_of("2026-10-20T00:00:00Z"),
                    day_of("2026-11-23T00:00:00Z"),
                    &[],
                ),
                memory_since: week_start(evening, &Utc),
            });
        source.cold_scan().expect("the scan succeeds");

        completed_opus_answer(&connection, "m2", "s1", "2026-11-29T23:59:40Z", finished);
        seconds.store(utc(read_at).timestamp(), Ordering::SeqCst);
        source.read_opencode(OpencodeRead::New);
        seconds.store(utc("2026-11-30T00:31:00Z").timestamp(), Ordering::SeqCst);
        source.maintain_ledger();

        let now = utc("2026-11-30T00:31:00Z");
        let expected = month_truth(&root.path, Some(&db), &Utc, now);
        let month = source.snapshot().month_usd.expect("the month is known");
        assert!(
            within(month, expected),
            "Sunday was captured without the answer read after midnight: month {month} vs truth {expected}"
        );
    }

    #[test]
    fn an_opencode_answer_finished_after_midnight_stays_in_sunday() {
        opencode_midnight(
            "oc-midnight",
            "2026-11-30T00:00:20Z",
            "2026-11-30T00:00:30Z",
        );
    }

    #[test]
    fn an_opencode_answer_read_before_midnight_stays_in_sunday() {
        opencode_midnight(
            "oc-midnight-control",
            "2026-11-29T23:59:50Z",
            "2026-11-29T23:59:55Z",
        );
    }

    fn opencode_lock(name: &str, locked: bool) {
        let root = TempRoot::new(name);
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        connection
            .execute_batch("pragma journal_mode = delete")
            .expect("the journal switches to delete");
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-22T10:00:00Z"),
            Some(ms("2026-11-22T10:02:00Z")),
            ms("2026-11-22T10:02:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-22T10:00:00Z",
            "2026-11-22T10:01:00Z",
        );
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = root
            .source(clock)
            .with_opencode(db.clone())
            .with_ledger(LedgerConfig {
                path: None,
                ledger: filled_ledger(
                    &Utc,
                    day_of("2026-11-03T00:00:00Z"),
                    day_of("2026-11-30T00:00:00Z"),
                    &[day_of("2026-11-22T00:00:00Z")],
                ),
                memory_since: week_start(now, &Utc),
            });
        source.cold_scan().expect("the scan succeeds");
        if locked {
            connection
                .execute_batch("begin exclusive")
                .expect("the write lock holds");
        }
        source.run_ledger_backfill_sync();
        if locked {
            connection
                .execute_batch("commit;")
                .expect("the writer commits");
        }
        source.run_ledger_backfill_sync();

        let expected = month_truth(&root.path, Some(&db), &Utc, now);
        assert!(within(expected, 4.0), "{expected}");
        let month = source.snapshot().month_usd;
        assert!(
            month.is_none_or(|usd| within(usd, expected)),
            "the locked read became a final day: month {month:?} vs truth {expected}"
        );
        assert!(month.is_some(), "the month stays unknown");
    }

    #[test]
    fn a_backfill_during_an_opencode_lock_is_not_stored_as_final() {
        opencode_lock("oc-lock", true);
    }

    #[test]
    fn a_backfill_without_an_opencode_lock_reads_opencode() {
        opencode_lock("oc-lock-control", false);
    }

    #[cfg(windows)]
    fn log_lock(name: &str, locked: bool) {
        use std::os::windows::fs::OpenOptionsExt;
        let root = TempRoot::new(name);
        root.write(
            "p/far.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-22T10:00:00.000Z"),
                opus_line("2026-11-22T10:01:00.000Z", "msg_far", "end_turn")
            ),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-11-03T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[day_of("2026-11-22T00:00:00Z")],
            ),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let lock = locked.then(|| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(root.path.join("p/far.jsonl"))
                .expect("the exclusive open succeeds")
        });
        source.run_ledger_backfill_sync();
        drop(lock);
        source.run_ledger_backfill_sync();

        let expected = month_truth(&root.path, None, &Utc, now);
        let month = source.snapshot().month_usd;
        assert!(
            month.is_none_or(|usd| within(usd, expected)),
            "a log the backfill could not open became a final day: month {month:?} vs truth {expected}"
        );
        assert!(month.is_some(), "the month stays unknown");
    }

    #[cfg(windows)]
    #[test]
    fn a_backfill_over_a_locked_log_is_not_stored_as_final() {
        log_lock("file-lock", true);
    }

    #[cfg(windows)]
    #[test]
    fn a_backfill_over_an_open_log_reads_it() {
        log_lock("file-lock-control", false);
    }

    fn zone_east(name: &str, memory_since: DateTime<Utc>) {
        let root = TempRoot::new(name);
        let east = chrono::FixedOffset::east_opt(3 * 3600).expect("valid offset");
        root.write(
            "p/a.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-30T05:00:00.000Z"),
                opus_line("2026-11-30T05:01:00.000Z", "msg_a", "end_turn")
            ),
            Some(epoch("2026-11-30T05:01:00Z")),
        );
        let (seconds, clock) = movable_clock(utc("2026-11-30T07:00:00Z"));
        let mut source = DataSource::new(
            SessionStore::new(root.path.clone(), Vec::new()),
            PriceTable::embedded(),
            clock,
            east,
        )
        .with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &east,
                day_of("2026-11-01T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[day_of("2026-11-29T00:00:00Z")],
            ),
            memory_since,
        });
        source.cold_scan().expect("the scan succeeds");
        source.run_ledger_backfill_sync();
        let stored_today = source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(day_of("2026-11-30T00:00:00Z"), &east));

        let path = root.path.join("p/a.jsonl");
        append_line(&path, &prompt("2026-11-30T18:00:00.000Z"));
        append_line(
            &path,
            &opus_line("2026-11-30T18:01:00.000Z", "msg_b", "end_turn"),
        );
        source.ingest_changed(vec![path]);

        let later = utc("2026-12-07T07:00:00Z");
        seconds.store(later.timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let expected = month_truth(&root.path, None, &east, later);
        assert!(within(expected, 8.0), "{expected}");
        let month = source.snapshot().month_usd;
        assert!(
            month.is_none_or(|usd| within(usd, expected)),
            "Monday was backfilled while still open (stored today: {stored_today}): month {month:?} vs truth {expected}"
        );
        assert!(month.is_some(), "the month stays unknown");
    }

    #[test]
    fn a_zone_change_east_never_backfills_the_open_day() {
        zone_east("zone-east", utc("2026-11-30T00:00:00Z"));
    }

    #[test]
    fn the_same_zone_all_along_keeps_monday_whole() {
        zone_east("zone-east-control", utc("2026-11-29T21:00:00Z"));
    }

    fn built_before(name: &str, built: &str) {
        let root = TempRoot::new(name);
        root.write(
            "p/w.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-25T10:00:00.000Z"),
                opus_line("2026-11-25T10:01:00.000Z", "msg_w", "end_turn")
            ),
            Some(epoch("2026-11-25T10:01:00Z")),
        );
        let built = utc(built);
        let (seconds, clock) = movable_clock(built);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-23T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(built, &Utc),
        });
        let scanned = utc("2026-11-30T00:31:00Z");
        seconds.store(scanned.timestamp(), Ordering::SeqCst);
        source.cold_scan().expect("the scan succeeds");
        source.run_ledger_backfill_sync();
        source.maintain_ledger();

        let expected = month_truth(&root.path, None, &Utc, scanned);
        assert!(within(expected, 4.0), "{expected}");
        let month = source.snapshot().month_usd;
        assert!(
            month.is_none_or(|usd| within(usd, expected)),
            "last week was captured from a memory that starts this Monday: month {month:?} vs truth {expected}"
        );
        assert!(month.is_some(), "the month stays unknown");
    }

    #[test]
    fn a_source_built_before_monday_and_scanned_after_keeps_last_week() {
        built_before("built-sunday", "2026-11-29T23:59:59Z");
    }

    #[test]
    fn a_source_built_and_scanned_on_monday_keeps_last_week() {
        built_before("built-monday", "2026-11-30T00:31:00Z");
    }

    fn streaming(name: &str, last_line: &str, captured: &str) {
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

    #[test]
    fn a_sunday_answer_still_streaming_after_two_minutes_is_not_frozen() {
        streaming(
            "streaming",
            "2026-11-30T00:04:00.000Z",
            "2026-11-30T00:02:30Z",
        );
    }

    #[test]
    fn a_sunday_answer_finished_inside_the_grace_is_whole() {
        streaming(
            "streaming-control",
            "2026-11-30T00:01:30.000Z",
            "2026-11-30T00:02:30Z",
        );
    }

    fn locked_opencode_db(root: &TempRoot) -> (PathBuf, rusqlite::Connection) {
        let db = root.path.join("opencode.db");
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, false);
        connection
            .execute_batch("pragma journal_mode = delete;")
            .expect("rollback journal");
        let at = ms("2026-11-22T10:00:00Z");
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "ses_far",
            at,
            Some(at + 60_000),
            at + 60_000,
        );
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "m_far",
            "ses_far",
            "assistant",
            at,
            at + 1_000,
            &crate::opencode_source::fixtures::answer_data(
                at,
                Some(at + 1_000),
                "claude-opus-5-5",
                1_000_000,
                0,
            ),
        );
        (db, connection)
    }

    fn far_day() -> NaiveDate {
        day_of("2026-11-22T00:00:00Z")
    }

    fn month_with_opencode(root: &TempRoot, db: &Path) -> DataSource<Utc> {
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = root
            .source(clock)
            .with_opencode(db.to_path_buf())
            .with_ledger(LedgerConfig {
                path: None,
                ledger: preseeded_ledger(now, &[far_day()]),
                memory_since: week_start(now, &Utc),
            });
        source.cold_scan().expect("the scan succeeds");
        source
    }

    #[test]
    fn a_locked_opencode_db_during_the_backfill_is_retried_later() {
        let free = TempRoot::new("oc-free");
        let (free_db, free_connection) = locked_opencode_db(&free);
        drop(free_connection);
        let mut control = month_with_opencode(&free, &free_db);
        control.run_ledger_backfill_sync();
        let expected = control.snapshot().month_usd.expect("control month");

        let locked = TempRoot::new("oc-locked");
        let (db, connection) = locked_opencode_db(&locked);
        connection
            .execute_batch("begin exclusive;")
            .expect("exclusive lock");
        let mut source = month_with_opencode(&locked, &db);
        source.run_ledger_backfill_sync();
        connection.execute_batch("commit;").expect("unlock");
        drop(connection);

        let (tx, rx) = mpsc::channel();
        source.attach_backfill_tx(tx);
        source.backfill_retry = None;
        source.start_ledger_backfill();
        let restarted = rx.recv_timeout(Duration::from_secs(5)).is_ok();
        let month = source.snapshot().month_usd;
        assert!(expected > 0.0);
        assert!(
            restarted || month.is_some_and(|usd| within(usd, expected)),
            "a backfill that could not read OpenCode stored the day as complete: month {month:?}, \
             expected {expected}"
        );
    }

    #[test]
    fn a_logs_root_missing_during_the_backfill_stores_zero_days() {
        let root = TempRoot::missing("root-missing");
        let days = collect_backfill_days(
            &root.path,
            &[],
            None,
            &PriceTable::embedded(),
            &Utc,
            utc("2026-11-22T00:00:00Z"),
            &[far_day()],
        );
        assert_eq!(
            days.len(),
            1,
            "a missing logs folder means no Claude: the backfill must still store the day as zero"
        );
        assert!(days[0].1.rows.is_empty(), "{:?}", days[0].1.rows);
        assert!(
            days[0].1.claude_absent,
            "a zero day written while the folder was away must be marked, \
             so it is recaptured when the folder appears"
        );
    }

    #[cfg(windows)]
    #[test]
    fn an_unreadable_logs_root_during_the_backfill_stores_no_complete_days() {
        let root = TempRoot::new("root-denied-backfill");
        let _denied = DeniedFolder::new(&root.path);
        let days = collect_backfill_days(
            &root.path,
            &[],
            None,
            &PriceTable::embedded(),
            &Utc,
            utc("2026-11-22T00:00:00Z"),
            &[far_day()],
        );
        assert!(
            days.is_empty(),
            "an unreadable logs folder still produced {} empty day(s) for the ledger",
            days.len()
        );
    }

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
            .with_opencode(marker)
            .with_ledger(LedgerConfig {
                path: None,
                ledger: preseeded_ledger(now, &[]),
                memory_since: week_start(now, &Utc),
            });
        source.backfill_running = true;
        let (events, _snapshots, handle) = spawn_loop(source, LoopTimings::default());
        std::thread::sleep(Duration::from_millis(300));
        let before = calls.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_secs(2));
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
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("scan");
        source.maintain_ledger();
        let _ = fs::remove_file(&path);
        for _ in 0..5 {
            source.maintain_ledger();
            source.start_ledger_backfill();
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
            memory_since: week_start(now, &Utc),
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
        let held = crate::config::write_atomically(&path, "new");
        let temp_left = root.path.join("days.json.tmp").exists();
        drop(reader);
        let later = crate::config::write_atomically(&path, "newer");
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
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let (tx, rx) = mpsc::channel();
        source.attach_backfill_tx(tx);
        source.start_ledger_backfill();
        source.start_ledger_backfill();
        let first = rx.recv_timeout(Duration::from_secs(5)).expect("a backfill");
        assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
        source.finish_ledger_backfill(first);
        source.start_ledger_backfill();
        assert!(!source.backfill_running, "a second backfill started");
        assert!(within(source.snapshot().month_usd.expect("month"), 4.0));
    }

    #[test]
    fn finishing_a_backfill_reports_whether_it_stored_a_new_day() {
        let root = TempRoot::new("finish-stored");
        let now = utc("2026-12-02T12:00:00Z");
        let (start, end) = day_bounds(far_day(), &Utc);
        let day = LedgerDay {
            start,
            end,
            rows: Vec::new(),
            claude_absent: false,
        };
        let (_, clock) = movable_clock(now);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[far_day()]),
            memory_since: week_start(now, &Utc),
        });
        assert!(source.finish_ledger_backfill(vec![(far_day(), day.clone())]));
        assert!(!source.finish_ledger_backfill(vec![(far_day(), day)]));
        assert!(!source.finish_ledger_backfill(Vec::new()));
    }

    #[test]
    fn a_cold_scan_after_monday_midnight_keeps_sunday_money() {
        let root = TempRoot::new("midnight-start");
        root.write(
            "p/sun.jsonl",
            &dated_session("2026-11-29", "msg_sun"),
            Some(epoch("2026-11-29T10:01:00Z")),
        );
        let sunday = day_of("2026-11-29T00:00:00Z");
        let built = utc("2026-11-29T23:59:59Z");
        let (seconds, clock) = movable_clock(built);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(utc("2026-11-30T00:31:00Z"), &[sunday]),
            memory_since: week_start(built, &Utc),
        });
        seconds.store(utc("2026-11-30T00:00:01Z").timestamp(), Ordering::SeqCst);
        source.cold_scan().expect("scan");
        seconds.store(utc("2026-11-30T00:31:00Z").timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let month = source.snapshot().month_usd;
        assert!(
            month.is_some_and(|usd| within(usd, 4.0)),
            "Sunday was captured from a memory that never read it: month {month:?}"
        );
    }

    #[test]
    fn a_logs_dir_run_keeps_a_memory_ledger() {
        let root = TempRoot::new("logs-dir");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let options = crate::cli::Options {
            logs_dir: Some(root.path.clone()),
            now: Some(utc("2026-12-02T12:00:00Z")),
            ..crate::cli::Options::default()
        };
        let settings = magic_island_core::settings::Settings::default();
        let mut source =
            crate::config::source_from_options(&options, &settings).expect("a source from options");
        source.cold_scan().expect("scan");
        source.run_ledger_backfill_sync();
        let month = source.snapshot().month_usd;
        assert!(
            month.is_some(),
            "a --logs-dir run has no ledger at all, the 30-day total stays a dash"
        );
    }

    #[test]
    fn the_backfill_reads_opencode_answers() {
        let root = TempRoot::new("oc-read");
        let (db, connection) = locked_opencode_db(&root);
        drop(connection);
        let mut source = month_with_opencode(&root, &db);
        let (tx, rx) = mpsc::channel();
        source.attach_backfill_tx(tx);
        source.start_ledger_backfill();
        let days = rx.recv_timeout(Duration::from_secs(5)).expect("a backfill");
        source.finish_ledger_backfill(days);
        let month = source.snapshot().month_usd;
        assert!(
            month.is_some_and(|usd| usd > 0.0),
            "the backfill lost the OpenCode answer: {month:?}"
        );
    }

    #[test]
    fn the_backfill_counts_a_filtered_folders_money() {
        let root = TempRoot::new("filters");
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        root.write(
            "x--t3-scratch-y/scratch.jsonl",
            &dated_session("2026-11-22", "msg_scratch"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = DataSource::new(
            SessionStore::new(root.path.clone(), vec!["--t3-scratch-".to_string()]),
            PriceTable::embedded(),
            clock,
            Utc,
        )
        .with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[far_day()]),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        let (tx, rx) = mpsc::channel();
        source.attach_backfill_tx(tx);
        source.start_ledger_backfill();
        let days = rx.recv_timeout(Duration::from_secs(5)).expect("a backfill");
        source.finish_ledger_backfill(days);
        let month = source.snapshot().month_usd;
        assert!(
            month.is_some_and(|usd| within(usd, 8.0)),
            "the backfill lost a filtered folder's money: {month:?}"
        );
    }

    fn backfill_month_with_db(name: &str, db: Option<&str>) -> Option<f64> {
        let root = TempRoot::new(name);
        root.write(
            "p/far.jsonl",
            &dated_session("2026-11-22", "msg_far"),
            Some(epoch("2026-11-22T10:01:00Z")),
        );
        let now = utc("2026-12-02T12:00:00Z");
        let (_, clock) = movable_clock(now);
        let mut source = root.source(clock);
        if let Some(file) = db {
            let path = root.path.join("oc").join(file);
            fs::create_dir_all(path.parent().expect("a parent")).expect("the folder exists");
            source = source.with_opencode(path);
        }
        let mut source = source.with_ledger(LedgerConfig {
            path: None,
            ledger: preseeded_ledger(now, &[day_of("2026-11-22T00:00:00Z")]),
            memory_since: week_start(now, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        source.run_ledger_backfill_sync();
        source.maintain_ledger();
        source.snapshot().month_usd
    }

    #[test]
    fn a_missing_opencode_db_still_backfills_the_claude_days() {
        let month = backfill_month_with_db("oc-missing", Some("opencode.db"));
        assert!(
            month.is_some_and(|usd| within(usd, 4.0)),
            "OpenCode is not installed (default db path, no file) and the 30 days stayed a dash: {month:?}"
        );
    }

    #[test]
    fn a_run_without_any_opencode_backfills_the_claude_days() {
        let month = backfill_month_with_db("oc-none", None);
        assert!(
            month.is_some_and(|usd| within(usd, 4.0)),
            "without OpenCode the month must hold the Claude days: {month:?}"
        );
    }

    fn late_opencode_month(name: &str, completed: &str) -> (f64, f64, f64) {
        let root = TempRoot::new(name);
        let db = opencode_db_in(&root);
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        let created = "2026-11-30T23:50:00Z";
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms(created),
            None,
            ms(created),
        );
        crate::opencode_source::fixtures::insert_answer(
            &connection,
            "m1",
            "s1",
            "assistant",
            ms(created),
            ms(created),
            &crate::opencode_source::fixtures::answer_data(
                ms(created),
                None,
                "claude-opus-5-5",
                0,
                0,
            ),
        );
        let evening = utc("2026-11-30T23:55:00Z");
        let (seconds, clock) = movable_clock(evening);
        let mut source = root
            .source(clock)
            .with_opencode(db.clone())
            .with_ledger(LedgerConfig {
                path: None,
                ledger: filled_ledger(
                    &Utc,
                    day_of("2026-10-25T00:00:00Z"),
                    day_of("2026-11-30T00:00:00Z"),
                    &[],
                ),
                memory_since: week_start(evening, &Utc),
            });
        source.cold_scan().expect("the scan succeeds");
        let finish = |at: &str| {
            connection
                .execute(
                    "update session_message set time_updated = ?1, data = ?2 where id = 'm1'",
                    rusqlite::params![
                        ms(at),
                        crate::opencode_source::fixtures::answer_data(
                            ms(created),
                            Some(ms(at)),
                            "claude-opus-5-5",
                            1_000_000,
                            0,
                        )
                    ],
                )
                .expect("the answer completes");
            connection
                .execute(
                    "update session_v2 set time_updated = ?1 where id = 's1'",
                    rusqlite::params![ms(at)],
                )
                .expect("the session updates");
        };
        let capture = "2026-12-01T00:31:00Z";
        let early = completed < capture;
        if early {
            seconds.store(utc(completed).timestamp(), Ordering::SeqCst);
            finish(completed);
            source.read_opencode(OpencodeRead::New);
        }
        seconds.store(utc(capture).timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        if !early {
            seconds.store(utc(completed).timestamp(), Ordering::SeqCst);
            finish(completed);
            source.read_opencode(OpencodeRead::New);
        }
        let now = utc("2026-12-01T01:00:00Z");
        seconds.store(now.timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let snapshot = source.snapshot();
        let truth = month_truth(&root.path, Some(&db), &Utc, now);
        (
            snapshot.month_usd.expect("the month is known"),
            snapshot.week_usd,
            truth,
        )
    }

    #[test]
    fn an_opencode_answer_completed_after_the_grace_still_reaches_the_month() {
        let (month, week, truth) = late_opencode_month("late-oc", "2026-12-01T00:45:00Z");
        assert!(
            month + 1e-9 >= week && within(month, truth),
            "Monday was captured before its answer completed: 30 days {month} < week {week}, truth {truth}"
        );
    }

    #[test]
    fn an_opencode_answer_completed_inside_the_grace_is_captured_whole() {
        let (month, week, truth) = late_opencode_month("late-oc-control", "2026-12-01T00:20:00Z");
        assert!(month + 1e-9 >= week && within(month, truth));
    }

    fn folder_present(name: &str) -> (Option<f64>, f64, f64) {
        let root = TempRoot::new(name);
        root.write(
            "p/mon.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-30T10:00:00.000Z"),
                opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
            ),
            Some(epoch("2026-11-30T10:01:00Z")),
        );
        let start = utc("2026-12-02T09:00:00Z");
        let (seconds, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(start - TimeDelta::minutes(30), &Utc),
        });
        source.cold_scan().expect("the folder reads");
        source.maintain_ledger();
        let now = utc("2026-12-02T10:00:00Z");
        seconds.store(now.timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let snapshot = source.snapshot();
        (
            snapshot.month_usd,
            snapshot.week_usd,
            month_truth(&root.path, None, &Utc, now),
        )
    }

    #[test]
    fn a_logs_folder_present_from_the_start_captures_this_week() {
        let (month, week, truth) = folder_present("root-present");
        assert!(
            month.is_some_and(|usd| within(usd, truth)),
            "the week was not captured from a whole memory: {month:?}, week {week}, truth {truth}"
        );
    }

    fn monday_log(root: &TempRoot) {
        root.write(
            "p/mon.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-30T10:00:00.000Z"),
                opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
            ),
            Some(epoch("2026-11-30T10:01:00Z")),
        );
    }

    fn old_log(root: &TempRoot) {
        root.write(
            "p/old.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-20T10:00:00.000Z"),
                opus_line("2026-11-20T10:01:00.000Z", "msg_old", "end_turn")
            ),
            Some(epoch("2026-11-20T10:01:00Z")),
        );
    }

    #[test]
    fn a_backfill_computed_while_the_folder_was_away_is_not_stored_as_absent_after_it_lands() {
        let root = TempRoot::missing("k10-late-backfill");
        let start = utc("2026-12-02T12:00:00Z");
        let (_seconds, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
            memory_since: week_start(start, &Utc),
        });
        let (sender, _receiver) = mpsc::channel();
        let mut watch = LogsWatch::new(root.path.clone(), None, sender);
        source
            .cold_scan()
            .expect("a missing folder reads as no Claude, not as an error");
        let dates = source
            .sync_plan(start)
            .expect("a ledger plan")
            .backfill_dates;
        let since = day_bounds(dates[0], &Utc).0;
        let in_flight = collect_backfill_days(
            &root.path,
            &[],
            None,
            &PriceTable::embedded(),
            &Utc,
            since,
            &dates,
        );
        assert!(
            in_flight.iter().all(|(_, day)| day.claude_absent),
            "the fixture must start with the folder away"
        );
        old_log(&root);
        watch.refresh(&mut source);
        source.finish_ledger_backfill(in_flight);
        source.maintain_ledger();
        let after = source.snapshot().month_usd;
        let truth = month_truth(&root.path, None, &Utc, start);
        for date in &dates {
            let stored = source
                .ledger
                .as_ref()
                .and_then(|ledger| ledger.stored_day(*date, &Utc));
            assert!(
                stored.is_none_or(|day| !day.claude_absent),
                "{date} stayed marked absent in the ledger although the folder was back"
            );
        }
        assert!(
            after.is_none_or(|usd| within(usd, truth)),
            "the in-flight backfill claimed a wrong month after the folder appeared: \
             {after:?} vs {truth}"
        );
        source.cold_scan().expect("the folder is there now");
        source.run_ledger_backfill_sync();
        source.maintain_ledger();
        let after_restart = source.snapshot().month_usd;
        drop(watch);
        assert!(
            after_restart.is_some_and(|usd| within(usd, truth)),
            "the month was not rebuilt from the folder after one more cold scan: \
             {after_restart:?} vs {truth}"
        );
    }

    #[test]
    fn a_logs_folder_that_appears_after_this_weeks_days_were_captured_is_not_left_at_zero() {
        let root = TempRoot::missing("k9-late-folder");
        let start = utc("2026-12-02T09:00:00Z");
        let (seconds, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(start, &Utc),
        });
        let (sender, _receiver) = mpsc::channel();
        let mut watch = LogsWatch::new(root.path.clone(), None, sender);
        source
            .cold_scan()
            .expect("a missing folder reads as no Claude, not as an error");
        source.maintain_ledger();
        let monday = day_of("2026-11-30T00:00:00Z");
        assert!(
            source
                .ledger
                .as_ref()
                .is_some_and(|ledger| ledger.contains_day(monday, &Utc)),
            "Monday was not stored as zero while the folder was away"
        );
        monday_log(&root);
        watch.refresh(&mut source);
        let now = utc("2026-12-02T10:00:00Z");
        seconds.store(now.timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let snapshot = source.snapshot();
        drop(watch);
        let truth = month_truth(&root.path, None, &Utc, now);
        assert!(
            snapshot.month_usd.is_some_and(|usd| within(usd, truth)),
            "days captured while the folder was away stayed at zero after it appeared: \
             30 days {:?}, week {}, truth {truth}",
            snapshot.month_usd,
            snapshot.week_usd
        );
    }

    #[test]
    fn a_logs_folder_that_appears_after_the_backfill_ran_is_not_left_at_zero() {
        let root = TempRoot::missing("k9-late-folder-backfill");
        let start = utc("2026-12-02T12:00:00Z");
        let (seconds, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
            memory_since: week_start(start, &Utc),
        });
        let (sender, _receiver) = mpsc::channel();
        let mut watch = LogsWatch::new(root.path.clone(), None, sender);
        source
            .cold_scan()
            .expect("a missing folder reads as no Claude, not as an error");
        source.run_ledger_backfill_sync();
        source.maintain_ledger();
        let old_day = day_of("2026-11-20T00:00:00Z");
        assert!(
            source
                .ledger
                .as_ref()
                .is_some_and(|ledger| ledger.contains_day(old_day, &Utc)),
            "the backfill did not store Nov 20 as zero while the folder was away"
        );
        old_log(&root);
        watch.refresh(&mut source);
        let now = utc("2026-12-03T12:00:00Z");
        seconds.store(now.timestamp(), Ordering::SeqCst);
        source.run_ledger_backfill_sync();
        source.maintain_ledger();
        let snapshot = source.snapshot();
        drop(watch);
        let truth = month_truth(&root.path, None, &Utc, now);
        assert!(
            snapshot.month_usd.is_some_and(|usd| within(usd, truth)),
            "days backfilled while the folder was away stayed at zero after it appeared: \
             30 days {:?}, truth {truth}",
            snapshot.month_usd
        );
    }

    #[cfg(windows)]
    struct DeniedFolder {
        path: PathBuf,
    }

    #[cfg(windows)]
    impl DeniedFolder {
        fn new(path: &Path) -> DeniedFolder {
            run_icacls(path, &["/deny", "*S-1-1-0:(OI)(CI)(RX)"]);
            DeniedFolder {
                path: path.to_path_buf(),
            }
        }
    }

    #[cfg(windows)]
    impl Drop for DeniedFolder {
        fn drop(&mut self) {
            run_icacls(&self.path, &["/remove:d", "*S-1-1-0"]);
        }
    }

    #[cfg(windows)]
    fn run_icacls(path: &Path, args: &[&str]) {
        let output = std::process::Command::new("icacls")
            .arg(path)
            .args(args)
            .output()
            .expect("icacls runs");
        assert!(
            output.status.success(),
            "icacls {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[cfg(windows)]
    fn folder_denied_at_start(name: &str) -> (Option<f64>, f64, f64) {
        let root = TempRoot::new(name);
        let start = utc("2026-12-02T09:00:00Z");
        let (seconds, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(start - TimeDelta::minutes(30), &Utc),
        });
        let monday = utc("2026-11-30T00:00:00Z").date_naive();
        let denied = DeniedFolder::new(&root.path);
        assert!(
            source.cold_scan().is_err(),
            "an unreadable logs folder must not read as no Claude"
        );
        source.maintain_ledger();
        assert!(
            !source
                .ledger
                .as_ref()
                .is_some_and(|ledger| ledger.contains_day(monday, &Utc)),
            "Monday was captured as final from a memory that could not read the folder"
        );
        drop(denied);
        root.write(
            "p/mon.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-30T10:00:00.000Z"),
                opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
            ),
            Some(epoch("2026-11-30T10:01:00Z")),
        );
        source.cold_scan().expect("the folder reads");
        let now = utc("2026-12-02T10:00:00Z");
        seconds.store(now.timestamp(), Ordering::SeqCst);
        source.maintain_ledger();
        let snapshot = source.snapshot();
        (
            snapshot.month_usd,
            snapshot.week_usd,
            month_truth(&root.path, None, &Utc, now),
        )
    }

    #[cfg(windows)]
    #[test]
    fn a_logs_folder_unreadable_at_the_start_does_not_freeze_this_week_at_zero() {
        let (month, week, truth) = folder_denied_at_start("root-denied");
        assert!(
            month.is_some_and(|usd| within(usd, truth)),
            "the week stayed wrong after the folder became readable: 30 days {month:?}, week {week}, truth {truth}"
        );
    }

    #[cfg(windows)]
    fn log_locked_at_scan(name: &str, locked: bool) -> (Option<f64>, f64) {
        use std::os::windows::fs::OpenOptionsExt;
        let root = TempRoot::new(name);
        root.write(
            "p/mon.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-30T10:00:00.000Z"),
                opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
            ),
            Some(epoch("2026-11-30T10:01:00Z")),
        );
        let start = utc("2026-12-02T09:00:00Z");
        let (_, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(start, &Utc),
        });
        let lock = locked.then(|| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(root.path.join("p/mon.jsonl"))
                .expect("the exclusive open succeeds")
        });
        source.cold_scan().expect("the folder reads");
        source.maintain_ledger();
        drop(lock);
        let ledger = source.ledger.take().expect("a ledger");
        let later = utc("2026-12-02T10:00:00Z");
        let (_, clock) = movable_clock(later);
        let mut restarted = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger,
            memory_since: week_start(later, &Utc),
        });
        restarted.cold_scan().expect("the folder reads");
        restarted.maintain_ledger();
        (
            restarted.snapshot().month_usd,
            month_truth(&root.path, None, &Utc, later),
        )
    }

    #[cfg(windows)]
    #[test]
    fn a_log_locked_during_the_cold_scan_is_not_captured_as_final() {
        let (month, truth) = log_locked_at_scan("scan-lock", true);
        assert!(
            month.is_none_or(|usd| within(usd, truth)),
            "a log the cold scan could not open was captured as a final day: month {month:?} vs truth {truth}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_log_open_during_the_cold_scan_is_captured_as_final() {
        let (month, truth) = log_locked_at_scan("scan-lock-control", false);
        assert!(
            month.is_some_and(|usd| within(usd, truth)),
            "the open log was not captured: {month:?} vs truth {truth}"
        );
    }

    fn backfill_stop_noted(source: &mut DataSource<Utc>) -> bool {
        let deadline = Instant::now() + Duration::from_secs(1);
        while Instant::now() < deadline {
            if source.note_backfill_stopped() {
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
            memory_since: week_start(now, &Utc),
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
        source.start_ledger_backfill();
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err() && !source.backfill_running,
            "a backfill restarted before the hour"
        );
        source.backfill_running = true;
        source.backfill_join = Some(std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(400));
        }));
        assert!(
            !source.note_backfill_stopped(),
            "a live thread counted as dead"
        );
        let (events, _snapshots, handle) = spawn_loop(source, LoopTimings::default());
        std::thread::sleep(Duration::from_millis(900));
        let before = calls.load(Ordering::SeqCst);
        std::thread::sleep(Duration::from_secs(2));
        let wakes = calls.load(Ordering::SeqCst) - before;
        drop(events);
        handle.join().expect("the loop ends");
        assert!(wakes < 3, "the loop still polls: {wakes}");
    }

    fn opencode_only(name: &str, ledger: Ledger, days: i64) -> (Option<f64>, f64, usize) {
        let root = TempRoot::missing(name);
        let folder = TempRoot::new(&format!("{name}-oc"));
        let db = folder.path.join("opencode.db");
        let connection = crate::opencode_source::fixtures::create_fixture_db(&db, true);
        crate::opencode_source::fixtures::insert_session(
            &connection,
            "s1",
            ms("2026-11-30T10:00:00Z"),
            Some(ms("2026-11-30T10:01:00Z")),
            ms("2026-11-30T10:01:00Z"),
        );
        completed_opus_answer(
            &connection,
            "m1",
            "s1",
            "2026-11-30T10:00:00Z",
            "2026-11-30T10:01:00Z",
        );
        drop(connection);
        let start = utc("2026-12-02T12:00:00Z");
        let (seconds, clock) = movable_clock(start);
        let mut source = root
            .source(clock)
            .with_opencode(db)
            .with_ledger(LedgerConfig {
                path: None,
                ledger,
                memory_since: week_start(start, &Utc),
            });
        let report = source
            .cold_scan()
            .expect("a logs folder that was never there means no Claude");
        assert_eq!(
            report.files, 0,
            "no Claude logs folder means no Claude files"
        );
        source.run_ledger_backfill_sync();
        source.maintain_ledger();
        let mut now = start;
        for step in 0..days * 4 {
            now += TimeDelta::hours(6);
            seconds.store(now.timestamp(), Ordering::SeqCst);
            if step % 4 == 0 {
                source.run_ledger_backfill_sync();
            }
            source.maintain_ledger();
        }
        let snapshot = source.snapshot();
        let today = now.date_naive();
        let missing = source.ledger.as_ref().map_or(0, |ledger| {
            ledger
                .missing(today - TimeDelta::days(29), today, &Utc)
                .len()
        });
        (snapshot.month_usd, snapshot.week_usd, missing)
    }

    #[test]
    fn an_opencode_only_user_sees_this_week_in_the_month() {
        let ledger = filled_ledger(
            &Utc,
            day_of("2026-10-25T00:00:00Z"),
            day_of("2026-11-30T00:00:00Z"),
            &[],
        );
        let (month, week, missing) = opencode_only("oc-only", ledger, 0);
        assert!(
            month.is_some_and(|usd| within(usd, week)),
            "a user without a Claude logs folder: 30 days {month:?}, week {week}, {missing} days missing"
        );
    }

    #[test]
    fn an_opencode_only_user_gets_a_month_within_thirty_five_days() {
        let empty = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
        let (month, _, missing) = opencode_only("oc-only-long", empty, 35);
        assert!(
            month.is_some(),
            "35 days of running without a Claude logs folder and the month is still a dash ({missing} days missing)"
        );
    }

    #[cfg(windows)]
    #[derive(Clone, Copy, PartialEq)]
    enum LiveRead {
        Open,
        LockedOnce,
        LockedThenDeleted,
        LockedThenVanishedOnAModify,
        LockedThenWrittenAgain,
    }

    #[cfg(windows)]
    struct LiveOutcome {
        month: Option<f64>,
        truth: f64,
        sessions: usize,
        tuesday_stored: bool,
    }

    #[cfg(windows)]
    fn ledger_has_day(source: &DataSource<Utc>, instant: &str) -> bool {
        source
            .ledger
            .as_ref()
            .is_some_and(|ledger| ledger.contains_day(utc(instant).date_naive(), &Utc))
    }

    #[cfg(windows)]
    fn live_read(name: &str, mode: LiveRead, days: i64) -> LiveOutcome {
        use std::os::windows::fs::OpenOptionsExt;
        let root = TempRoot::new(name);
        root.write(
            "p/mon.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-11-30T10:00:00.000Z"),
                opus_line("2026-11-30T10:01:00.000Z", "msg_mon", "end_turn")
            ),
            Some(epoch("2026-11-30T10:01:00Z")),
        );
        let start = utc("2026-12-01T12:00:00Z");
        let (seconds, clock) = movable_clock(start);
        let mut source = root.source(clock).with_ledger(LedgerConfig {
            path: None,
            ledger: filled_ledger(
                &Utc,
                day_of("2026-10-25T00:00:00Z"),
                day_of("2026-11-30T00:00:00Z"),
                &[],
            ),
            memory_since: week_start(start, &Utc),
        });
        source.cold_scan().expect("the scan succeeds");
        seconds.store(utc("2026-12-01T13:00:00Z").timestamp(), Ordering::SeqCst);
        root.write(
            "p/tue.jsonl",
            &format!(
                "{}\n{}",
                prompt("2026-12-01T12:59:00.000Z"),
                opus_line("2026-12-01T13:00:00.000Z", "msg_tue", "end_turn")
            ),
            Some(epoch("2026-12-01T13:00:00Z")),
        );
        let tuesday = root.path.join("p/tue.jsonl");
        let exclusive = || {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&tuesday)
                .expect("the exclusive open succeeds")
        };
        let locked_first = mode != LiveRead::Open;
        let lock = locked_first.then(exclusive);
        source.ingest_changed([tuesday.clone()]);
        drop(lock);
        if mode == LiveRead::LockedThenDeleted {
            fs::remove_file(&tuesday).expect("the log is deleted");
            let event = notify::Event::new(notify::EventKind::Remove(RemoveKind::File))
                .add_path(tuesday.clone());
            source.ingest_changed(changed_logs(&event));
        }
        if mode == LiveRead::LockedThenVanishedOnAModify {
            fs::remove_file(&tuesday).expect("the log is deleted");
            source.ingest_changed([tuesday.clone()]);
        }
        if mode == LiveRead::LockedThenWrittenAgain {
            root.write(
                "p/tue.jsonl",
                &format!(
                    "{}\n{}\n{}",
                    prompt("2026-12-01T12:59:00.000Z"),
                    opus_line("2026-12-01T13:00:00.000Z", "msg_tue", "end_turn"),
                    opus_line("2026-12-01T13:05:00.000Z", "msg_tue_2", "end_turn")
                ),
                Some(epoch("2026-12-01T13:05:00Z")),
            );
            source.ingest_changed([tuesday.clone()]);
        }
        let mut now = utc("2026-12-01T13:00:00Z");
        for step in 0..days * 4 {
            now += TimeDelta::hours(6);
            seconds.store(now.timestamp(), Ordering::SeqCst);
            if step % 4 == 1 {
                let day = now.format("%Y-%m-%d").to_string();
                let relative = format!("p/d{step}.jsonl");
                root.write(
                    &relative,
                    &format!(
                        "{}\n{}",
                        prompt(&format!("{day}T11:00:00.000Z")),
                        opus_line(
                            &format!("{day}T11:01:00.000Z"),
                            &format!("msg_{step}"),
                            "end_turn"
                        )
                    ),
                    Some(epoch(&format!("{day}T11:01:00Z"))),
                );
                source.ingest_changed([root.path.join(relative)]);
            }
            source.maintain_ledger();
        }
        let snapshot = source.snapshot();
        LiveOutcome {
            month: snapshot.month_usd,
            truth: month_truth(&root.path, None, &Utc, now),
            sessions: source.store.sessions().count(),
            tuesday_stored: ledger_has_day(&source, "2026-12-01T00:00:00Z"),
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_log_locked_once_during_a_live_read_does_not_dash_the_month_for_good() {
        let outcome = live_read("live-locked", LiveRead::LockedOnce, 21);
        assert!(
            outcome.month.is_some(),
            "one failed read of a log that is never written again keeps the 30 days a dash for 21 days"
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_deleted_log_after_a_failed_read_does_not_dash_the_month() {
        let outcome = live_read("live-deleted", LiveRead::LockedThenDeleted, 21);
        assert!(
            outcome.month.is_some_and(|usd| within(usd, outcome.truth)),
            "a deleted log stays a failed read: 30 days {:?}, truth {}",
            outcome.month,
            outcome.truth
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_live_read_is_not_counted_short() {
        let outcome = live_read("live-short", LiveRead::LockedOnce, 3);
        assert!(
            outcome.month.is_none_or(|usd| within(usd, outcome.truth)),
            "a log the live read could not open was counted short: 30 days {:?}, truth {}",
            outcome.month,
            outcome.truth
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_log_written_again_brings_the_month_back() {
        let outcome = live_read("live-rewritten", LiveRead::LockedThenWrittenAgain, 3);
        assert!(
            outcome.month.is_some_and(|usd| within(usd, outcome.truth)) && outcome.tuesday_stored,
            "a successful re-read did not clear the failure: 30 days {:?}, truth {}",
            outcome.month,
            outcome.truth
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_log_that_vanishes_before_its_next_read_brings_the_month_back() {
        let outcome = live_read("live-vanished", LiveRead::LockedThenVanishedOnAModify, 3);
        assert!(
            outcome.month.is_some_and(|usd| within(usd, outcome.truth)),
            "a vanished log stayed a failed read: 30 days {:?}, truth {}",
            outcome.month,
            outcome.truth
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_failed_read_does_not_keep_old_sessions_in_memory() {
        let open = live_read("live-open-mem", LiveRead::Open, 21);
        let locked = live_read("live-locked-mem", LiveRead::LockedOnce, 21);
        assert!(
            locked.sessions <= open.sessions + 1,
            "a failed read holds {} sessions in memory against {}",
            locked.sessions,
            open.sessions
        );
    }
}
