use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, TimeZone};

use magic_island_core::island::IslandSnapshot;
use magic_island_core::ledger::LedgerDay;
use magic_island_core::limits::LimitWindow;
use magic_island_core::pricing::ModelPrice;
use magic_island_core::settings::{IslandSpeedMode, SpeedWindow};
use magic_island_core::usage::{UsagePeriod, UsageReport};

use super::*;

const BACKFILL_POLL: Duration = Duration::from_millis(100);
const SPEED_REBUILD: Duration = Duration::from_secs(5);

pub(super) fn speed_rebuild_interval(island_window: SpeedWindow) -> Duration {
    SPEED_REBUILD.min(Duration::from_secs_f64(
        island_window.seconds() as f64 / 2.0,
    ))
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
