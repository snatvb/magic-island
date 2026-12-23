#[macro_use]
extern crate magic_island_log;

pub mod sources;
mod t3_source;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_domain::agent::{Agent, AgentError, AgentSpec};
use magic_island_domain::compare::CompareQuery;
use magic_island_domain::limits::LimitWindow;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::{Provider, Session};
use magic_island_island::buckets::{BucketScope, usage_buckets};
use magic_island_island::compare::{CompareReport, compare_report, used_recently};
use magic_island_island::usage::{UsageReport, usage_report};
#[cfg(test)]
use magic_island_ledger::LedgerDay;
use magic_island_ledger::Memory;
use magic_island_ledger::{Ledger, LedgerFacts, LedgerProgress, ledger_progress};
use magic_island_pricing::{PriceSettings, PriceTable};
use magic_island_protocol::{BackfillUrgency, Clock, DataEvent, SpeedWindowSwitches};

mod backfill;
use backfill::BackfillMessage;
mod event_loop;
mod loop_time;
mod memory;
mod peers;
pub use peers::PeerOutput;
mod provisional;
mod shown;
use shown::shown_ledger;
mod snapshot;
pub use snapshot::PeerView;
mod speed_tick;
use speed_tick::shown_speed_interval;
mod t3;
mod watch;
pub use event_loop::*;
pub use loop_time::{LoopTime, RealTime};
use t3::*;
pub use watch::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub files: usize,
    pub elapsed: Duration,
    pub sessions: Vec<(Provider, usize)>,
}

type SessionKey = (Provider, String);

struct AgentSlot {
    spec: Arc<dyn AgentSpec>,
    agent: Box<dyn Agent>,
}

pub struct DataSource<Tz: TimeZone> {
    agents: Vec<AgentSlot>,
    t3: Option<T3Part>,
    prices: PriceTable,
    limits: BTreeMap<Provider, Vec<LimitWindow>>,
    limit_problems: BTreeMap<Provider, String>,
    speed: SpeedWindowSwitches,
    clock: Clock,
    tz: Tz,
    ledger: Option<Ledger>,
    provisional: Option<Ledger>,
    ledger_path: Option<PathBuf>,
    memory_since: Option<DateTime<Utc>>,
    scan_whole: bool,
    backfill_running: bool,
    backfill_generation: u64,
    backfill_cancel: Option<Arc<AtomicBool>>,
    backfill_retry: Option<Instant>,
    ledger_warned: bool,
    backfill_tx: Option<Sender<BackfillMessage>>,
    set_backfill_thread_urgent: fn(bool),
    backfill_join: Option<std::thread::JoinHandle<()>>,
    backfill_urgency: BackfillUrgency,
    backfill_urgent_seen: bool,
    peer_output: Option<Box<dyn PeerOutput>>,
}

pub struct LedgerConfig {
    pub path: Option<PathBuf>,
    pub ledger: Ledger,
    pub memory_since: DateTime<Utc>,
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn new(prices: PriceTable, clock: Clock, tz: Tz) -> DataSource<Tz> {
        DataSource {
            agents: Vec::new(),
            t3: None,
            prices,
            limits: BTreeMap::new(),
            limit_problems: BTreeMap::new(),
            speed: SpeedWindowSwitches::default(),
            clock,
            tz,
            ledger: None,
            provisional: None,
            ledger_path: None,
            memory_since: None,
            scan_whole: false,
            backfill_running: false,
            backfill_generation: 0,
            backfill_cancel: None,
            backfill_retry: None,
            ledger_warned: false,
            backfill_tx: None,
            set_backfill_thread_urgent: |_| {},
            backfill_join: None,
            backfill_urgency: BackfillUrgency::default(),
            backfill_urgent_seen: false,
            peer_output: None,
        }
    }

    pub fn with_agent(mut self, spec: Arc<dyn AgentSpec>) -> DataSource<Tz> {
        let agent = spec.open();
        self.agents.push(AgentSlot { spec, agent });
        self
    }

    pub fn attach_backfill_tx(&mut self, tx: Sender<BackfillMessage>) {
        self.backfill_tx = Some(tx);
    }

    pub fn with_backfill_thread_priority(self, set_urgent: fn(bool)) -> DataSource<Tz> {
        DataSource {
            set_backfill_thread_urgent: set_urgent,
            ..self
        }
    }

    pub fn with_speed_switches(self, speed: SpeedWindowSwitches) -> DataSource<Tz> {
        DataSource { speed, ..self }
    }

    pub fn speed_switches(&self) -> SpeedWindowSwitches {
        self.speed.clone()
    }

    pub fn cold_scan(&mut self) -> Result<ScanReport, AgentError> {
        let started = Instant::now();
        let window = self.scan_window();
        self.read_t3();
        self.scan_whole = false;
        let mut files = 0;
        let mut sessions = Vec::new();
        let mut failure = None;
        for slot in &mut self.agents {
            let outcome = slot.agent.read_window(window);
            log_agent_warning(slot.agent.as_mut());
            match outcome {
                Ok(report) => {
                    files += report.files;
                    sessions.extend(report.sessions.map(|count| (slot.spec.provider(), count)));
                }
                Err(error) => {
                    failure.get_or_insert(error);
                }
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
        let present = self.providers_absent(false);
        let dropped = self
            .ledger
            .as_mut()
            .is_some_and(|ledger| drop_returned(ledger, &present));
        if dropped {
            self.save_ledger();
        }
        self.scan_whole = true;
        if self.ledger.is_some() {
            self.memory_since = Some(window.since);
        }
        Ok(ScanReport {
            files,
            elapsed: started.elapsed(),
            sessions,
        })
    }

    pub fn set_limits(
        &mut self,
        provider: Provider,
        windows: Vec<LimitWindow>,
        problem: Option<String>,
    ) {
        self.limits.insert(provider, windows);
        match problem {
            Some(text) => {
                self.limit_problems.insert(provider, text);
            }
            None => {
                self.limit_problems.remove(&provider);
            }
        }
    }

    pub fn set_price_settings(&mut self, settings: PriceSettings) {
        let tiers_before = self.prices.tiers();
        self.prices.set_price_settings(settings);
        if self.prices.tiers() != tiers_before {
            self.recount_ledger();
        }
    }

    fn sessions(&self) -> impl Iterator<Item = &Session> {
        self.agents.iter().flat_map(|slot| slot.agent.sessions())
    }

    fn providers_absent(&self, absent: bool) -> BTreeSet<Provider> {
        self.agents
            .iter()
            .filter(|slot| slot.agent.absent() == absent)
            .map(|slot| slot.spec.provider())
            .collect()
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
        self.usage_report_with(&self.speed, &self.prices, period)
    }

    pub fn usage_report_for(&self, view: &PeerView, period: UsagePeriod) -> UsageReport {
        self.usage_report_with(&view.switches, &view.prices, period)
    }

    fn usage_report_with(
        &self,
        switches: &SpeedWindowSwitches,
        prices: &PriceTable,
        period: UsagePeriod,
    ) -> UsageReport {
        let input = self.report_input(switches);
        let mut report = usage_report(
            self.shown_sessions(switches),
            &input.merged,
            prices,
            input.memory,
            period,
            input.now,
            &self.tz,
        );
        let progress = self.ledger_progress(&input, period);
        report.complete = complete_with(progress.as_ref(), report.complete);
        report.ledger = progress.unwrap_or_default();
        report
    }

    pub fn compare_report(&self, query: &CompareQuery) -> CompareReport {
        let input = self.report_input(&self.speed);
        let scope = BucketScope {
            sessions: self.shown_sessions(&self.speed).collect(),
            ledger: &input.merged,
            prices: &self.prices,
            memory: input.memory,
            now: input.now,
            tz: &self.tz,
        };
        let buckets = usage_buckets(&scope, query.period);
        let recently = if query.period == UsagePeriod::Days30 {
            used_recently(&buckets, &self.prices)
        } else {
            used_recently(&usage_buckets(&scope, UsagePeriod::Days30), &self.prices)
        };
        let mut report = compare_report(buckets, &self.prices, query, &recently, &self.tz);
        report.complete = complete_with(
            self.ledger_progress(&input, query.period).as_ref(),
            report.complete,
        );
        report
    }
}

struct ReportInput<'a> {
    now: DateTime<Utc>,
    memory: Memory,
    dates: Vec<NaiveDate>,
    merged: Cow<'a, Ledger>,
}

impl<Tz: TimeZone> DataSource<Tz> {
    fn report_input(&self, switches: &SpeedWindowSwitches) -> ReportInput<'_> {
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
        let merged = match self.ledger.as_ref() {
            Some(stored) => self.with_provisional_days(stored, &dates),
            None => Cow::Owned(self.with_provisional_days(ledger, &dates).into_owned()),
        };
        ReportInput {
            now,
            memory,
            dates,
            merged: shown_ledger(merged, switches),
        }
    }

    fn ledger_progress(
        &self,
        input: &ReportInput<'_>,
        period: UsagePeriod,
    ) -> Option<LedgerProgress> {
        let stored = self.ledger.as_ref()?;
        Some(ledger_progress(
            LedgerFacts {
                ledger: stored,
                provisional: &input.dates,
                memory_since: input.memory.since,
                loading: self.backfill_running,
            },
            period.window(input.now, &self.tz),
            &self.tz,
        ))
    }
}

fn complete_with(progress: Option<&LedgerProgress>, complete: bool) -> bool {
    complete && !progress.is_some_and(|progress| progress.recounting)
}

fn drop_returned(ledger: &mut Ledger, present: &BTreeSet<Provider>) -> bool {
    let mut dropped = false;
    for provider in present {
        dropped |= ledger.drop_absent(*provider);
    }
    dropped
}

pub fn cold_scan_message(result: &Result<ScanReport, AgentError>) -> String {
    match result {
        Ok(report) => {
            let mut text = format!(
                "cold scan: {} files, {} ms",
                report.files,
                report.elapsed.as_millis()
            );
            for (provider, sessions) in &report.sessions {
                let _ = write!(text, "; {}: {sessions} sessions", provider.key());
            }
            text
        }
        Err(error) => error.to_string(),
    }
}

#[cfg(test)]
mod tests;
