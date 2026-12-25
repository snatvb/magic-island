use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use chrono::TimeZone;

use magic_island_domain::compare::CompareQuery;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_island::IslandSnapshot;
use magic_island_island::compare::CompareReport;
use magic_island_island::usage::UsageReport;
use magic_island_pricing::PriceSettings;

use super::peers::Peers;
use super::*;

pub(super) fn log_agent_warning(agent: &mut dyn Agent) {
    if let Some(warning) = agent.take_warning() {
        log_line!("{warning}");
    }
}

pub(crate) const BACKFILL_POLL: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopTimings {
    pub batch: Duration,
    pub between_snapshots: Duration,
    pub idle_rebuild: Duration,
    pub link_wait: Duration,
    pub poll: Duration,
}

impl Default for LoopTimings {
    fn default() -> LoopTimings {
        LoopTimings {
            batch: Duration::from_millis(250),
            between_snapshots: Duration::from_secs(1),
            idle_rebuild: Duration::from_secs(30),
            link_wait: Duration::from_secs(30),
            poll: Duration::from_secs(2),
        }
    }
}

fn batch_deadline(
    event: &DataEvent,
    now: Instant,
    last_built: Instant,
    timings: LoopTimings,
) -> Instant {
    let batch_end = now + timings.batch;
    match event {
        DataEvent::Changed { .. } => batch_end.max(last_built + timings.between_snapshots),
        _ => batch_end,
    }
}

pub fn update_message(files: usize, elapsed: Duration) -> String {
    format!("update: {files} files, {} ms", elapsed.as_millis())
}

#[derive(Default)]
struct Changes {
    paths: BTreeMap<Provider, BTreeSet<PathBuf>>,
    refresh: bool,
}

fn remember_change(changes: &mut Changes, event: &DataEvent) {
    if let DataEvent::Changed { provider, paths } = event {
        changes
            .paths
            .entry(*provider)
            .or_default()
            .extend(paths.iter().cloned());
    }
    if matches!(event, DataEvent::Refresh) {
        changes.refresh = true;
    }
}

fn remember_limits(latest: &mut BTreeMap<Provider, DataEvent>, event: &DataEvent) {
    if let DataEvent::Limits { provider, .. } = event {
        latest.insert(*provider, event.clone());
    }
}

fn remember_prices(latest: &mut Option<PriceSettings>, event: &DataEvent) {
    if let DataEvent::Prices(settings) = event {
        *latest = Some(settings.clone());
    }
}

fn remember_usage(latest: &mut Option<UsagePeriod>, event: &DataEvent) {
    if let DataEvent::UsageRequested(period) = event {
        *latest = Some(*period);
    }
}

fn remember_compare(latest: &mut Option<CompareQuery>, event: &DataEvent) {
    if let DataEvent::CompareRequested(query) = event {
        *latest = Some(query.clone());
    }
}

struct BackfillLanding {
    received: bool,
    finished: bool,
    days_added: bool,
}

impl BackfillLanding {
    fn changes_usage(&self) -> bool {
        self.days_added || self.finished
    }
}

fn land_backfill<Tz>(
    source: &mut DataSource<Tz>,
    rx: &Receiver<BackfillMessage>,
    now: Instant,
) -> BackfillLanding
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    let messages: Vec<BackfillMessage> = rx.try_iter().collect();
    let received = !messages.is_empty();
    let finished = messages.iter().any(BackfillMessage::is_done);
    let days_added = source.receive_backfill_messages(messages, now);
    if finished {
        source.start_ledger_backfill(now);
    }
    BackfillLanding {
        received,
        finished,
        days_added,
    }
}

fn deliver_usage(
    report: UsageReport,
    pending: &mut Option<UsageReport>,
    on_usage: &mut impl FnMut(UsageReport),
) {
    *pending = (!report.complete).then(|| report.clone());
    on_usage(report);
}

fn deliver_compare(
    report: CompareReport,
    pending: &mut Option<CompareReport>,
    on_compare: &mut impl FnMut(CompareReport),
) {
    *pending = (!report.complete).then(|| report.clone());
    on_compare(report);
}

fn redeliver_incomplete_usage<Tz: TimeZone>(
    source: &mut DataSource<Tz>,
    pending: &mut Option<UsageReport>,
    on_usage: &mut impl FnMut(UsageReport),
) {
    let Some(sent) = pending.as_ref() else {
        return;
    };
    let report = source.usage_report(sent.period);
    if report != *sent {
        deliver_usage(report, pending, on_usage);
    }
}

fn redeliver_incomplete_compare<Tz: TimeZone>(
    source: &mut DataSource<Tz>,
    pending: &mut Option<CompareReport>,
    on_compare: &mut impl FnMut(CompareReport),
) {
    let Some(sent) = pending.as_ref() else {
        return;
    };
    let report = source.compare_report(&sent.query);
    if report != *sent {
        deliver_compare(report, pending, on_compare);
    }
}

fn read_batch<Tz: TimeZone>(source: &mut DataSource<Tz>, changes: &Changes) -> (usize, bool) {
    let window = source.scan_window();
    let mut count = 0;
    let mut polled = false;
    for slot in &mut source.agents {
        let changed = changes.paths.get(&slot.spec.provider());
        if slot.agent.polls() && changed.is_none() && !changes.refresh {
            continue;
        }
        let paths = changed.into_iter().flatten().cloned().collect();
        let read = slot.agent.read_changes(paths, window);
        log_agent_warning(slot.agent.as_mut());
        count += read;
        polled |= slot.agent.polls();
    }
    (count, polled)
}

pub(super) fn poll_agents<Tz: TimeZone>(
    source: &mut DataSource<Tz>,
    timings: LoopTimings,
    time: &impl LoopTime,
) -> bool {
    let known = source.session_keys();
    let window = source.scan_window();
    let mut read = false;
    for slot in &mut source.agents {
        if slot.agent.polls() && slot.agent.present() && !slot.agent.unchanged() {
            slot.agent.read_changes(Vec::new(), window);
            log_agent_warning(slot.agent.as_mut());
            read = true;
        }
    }
    let fresh = source.sessions_beyond(&known);
    let relink = source.awaits_links(fresh, time.now(), timings.link_wait);
    if relink {
        source.read_t3();
    }
    read || relink
}

fn maintenance_if_due<Tz>(
    source: &mut DataSource<Tz>,
    on_maintenance: &mut impl FnMut(&mut DataSource<Tz>),
    last_maintenance: &mut Instant,
    timings: LoopTimings,
    time: &impl LoopTime,
) -> bool
where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
{
    if time.now().saturating_duration_since(*last_maintenance) < timings.idle_rebuild {
        return false;
    }
    source.maintain_ledger();
    source.read_all_agents();
    source.read_t3();
    on_maintenance(source);
    source.start_ledger_backfill(time.now());
    *last_maintenance = time.now();
    true
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub(super) fn read_all_agents(&mut self) {
        let window = self.scan_window();
        for slot in &mut self.agents {
            slot.agent.read_changes(Vec::new(), window);
            log_agent_warning(slot.agent.as_mut());
        }
    }

    #[cfg(test)]
    pub fn read_changed(&mut self, provider: Provider, paths: Vec<PathBuf>) -> usize {
        let window = self.scan_window();
        self.agents
            .iter_mut()
            .find(|slot| slot.spec.provider() == provider)
            .map_or(0, |slot| {
                let read = slot.agent.read_changes(paths, window);
                log_agent_warning(slot.agent.as_mut());
                read
            })
    }

    #[cfg(test)]
    pub fn polls_unchanged(&self) -> bool {
        self.agents
            .iter()
            .filter(|slot| slot.agent.polls())
            .all(|slot| slot.agent.unchanged())
    }
}

fn polled_session_running<Tz: TimeZone>(source: &DataSource<Tz>) -> bool {
    let now = (source.clock)();
    source
        .agents
        .iter()
        .filter(|slot| slot.agent.polls())
        .flat_map(|slot| slot.agent.sessions())
        .any(|session| session.running_since(now).is_some())
}

fn polling<Tz: TimeZone>(published: &IslandSnapshot, source: &DataSource<Tz>) -> bool {
    let some_present = source
        .agents
        .iter()
        .any(|slot| slot.agent.polls() && slot.agent.present());
    let running_row = published.rows.iter().any(|row| row.running_since.is_some());
    some_present && (running_row || polled_session_running(source))
}

pub struct Outputs<M, S, U, C> {
    pub on_maintenance: M,
    pub on_snapshot: S,
    pub on_usage: U,
    pub on_compare: C,
}

pub fn run_loop<Tz, M, S, U, C>(
    mut source: DataSource<Tz>,
    events: Receiver<DataEvent>,
    time: impl LoopTime,
    timings: LoopTimings,
    outputs: Outputs<M, S, U, C>,
) where
    Tz: TimeZone + Send + 'static,
    Tz::Offset: Send,
    M: FnMut(&mut DataSource<Tz>),
    S: FnMut(IslandSnapshot),
    U: FnMut(UsageReport),
    C: FnMut(CompareReport),
{
    let Outputs {
        mut on_maintenance,
        mut on_snapshot,
        mut on_usage,
        mut on_compare,
    } = outputs;
    let mut last = source.snapshot();
    on_snapshot(last.clone());
    let mut last_built = time.now();
    let mut peers = Peers::new(source.peer_output.take());
    peers.announce_own_view(&source);
    let mut last_maintenance = time.now();
    let mut last_poll = time.now();
    let (backfill_tx, backfill_rx) = mpsc::channel();
    source.attach_backfill_tx(backfill_tx);
    source.start_ledger_backfill(time.now());
    let mut pending_usage: Option<UsageReport> = None;
    let mut pending_compare: Option<CompareReport> = None;
    loop {
        let is_polling = polling(&last, &source);
        let base = if is_polling {
            timings.idle_rebuild.min(
                timings
                    .poll
                    .saturating_sub(time.now().saturating_duration_since(last_poll)),
            )
        } else {
            timings.idle_rebuild
        };
        let own_timeout = if source.backfill_running {
            base.min(BACKFILL_POLL)
        } else {
            base
        };
        let speed_interval = shown_speed_interval(&source.speed, &last);
        let own_timeout = speed_interval.map_or(own_timeout, |interval| {
            let since_built = time.now().saturating_duration_since(last_built);
            own_timeout.min(interval.saturating_sub(since_built))
        });
        let timeout = peers
            .until_speed_tick(time.now())
            .map_or(own_timeout, |peer_tick| peer_tick.min(own_timeout));
        let own_speed_tick = speed_interval.is_some() && timeout == own_timeout;
        let first = match time.recv(&events, timeout) {
            Ok(event) => event,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                let maintained = maintenance_if_due(
                    &mut source,
                    &mut on_maintenance,
                    &mut last_maintenance,
                    timings,
                    &time,
                );
                let read = if maintained {
                    last_poll = time.now();
                    true
                } else if is_polling
                    && time.now().saturating_duration_since(last_poll) >= timings.poll
                {
                    let polled = poll_agents(&mut source, timings, &time);
                    last_poll = time.now();
                    polled
                } else {
                    false
                };
                let landing = land_backfill(&mut source, &backfill_rx, time.now());
                let died = !landing.received && source.note_backfill_stopped(time.now());
                if read || landing.received || died || own_speed_tick {
                    let snapshot = source.snapshot();
                    last_built = time.now();
                    if snapshot != last {
                        on_snapshot(snapshot.clone());
                        last = snapshot;
                    }
                    peers.refresh_all(&source, &last, time.now());
                } else {
                    peers.refresh_ticking(&source, time.now());
                }
                if landing.changes_usage() || maintained {
                    redeliver_incomplete_usage(&mut source, &mut pending_usage, &mut on_usage);
                    redeliver_incomplete_compare(
                        &mut source,
                        &mut pending_compare,
                        &mut on_compare,
                    );
                }
                continue;
            }
        };
        let started = Instant::now();
        let mut deadline = batch_deadline(&first, time.now(), last_built, timings);
        let mut changes = Changes::default();
        let mut latest_limits = BTreeMap::new();
        let mut latest_prices: Option<PriceSettings> = None;
        let mut usage_request: Option<UsagePeriod> = None;
        let mut compare_request: Option<CompareQuery> = None;
        remember_change(&mut changes, &first);
        remember_limits(&mut latest_limits, &first);
        remember_prices(&mut latest_prices, &first);
        remember_usage(&mut usage_request, &first);
        remember_compare(&mut compare_request, &first);
        peers.remember(&first);
        let mut disconnected = false;
        loop {
            let now = time.now();
            if now >= deadline {
                break;
            }
            match time.recv(&events, deadline - now) {
                Ok(event) => {
                    deadline =
                        deadline.min(batch_deadline(&event, time.now(), last_built, timings));
                    remember_change(&mut changes, &event);
                    remember_limits(&mut latest_limits, &event);
                    remember_prices(&mut latest_prices, &event);
                    remember_usage(&mut usage_request, &event);
                    remember_compare(&mut compare_request, &event);
                    peers.remember(&event);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }
        source.resume_urgent_backfill(time.now());
        for event in latest_limits.into_values() {
            if let DataEvent::Limits {
                provider,
                windows,
                problem,
            } = event
            {
                source.set_limits(provider, windows, problem);
            }
        }
        if let Some(settings) = latest_prices {
            source.set_price_settings(settings);
            source.start_ledger_backfill(time.now());
        }
        let landing = land_backfill(&mut source, &backfill_rx, time.now());
        let known = source.session_keys();
        let (count, polled) = read_batch(&mut source, &changes);
        if polled {
            last_poll = time.now();
        }
        let fresh = source.sessions_beyond(&known);
        let relink = source.awaits_links(fresh, time.now(), timings.link_wait);
        let maintained = maintenance_if_due(
            &mut source,
            &mut on_maintenance,
            &mut last_maintenance,
            timings,
            &time,
        );
        if relink && !maintained {
            source.read_t3();
        }
        if maintained {
            last_poll = time.now();
        }
        if let Some(period) = usage_request {
            let report = source.usage_report(period);
            deliver_usage(report, &mut pending_usage, &mut on_usage);
        } else if landing.changes_usage() || maintained {
            redeliver_incomplete_usage(&mut source, &mut pending_usage, &mut on_usage);
        }
        if let Some(query) = compare_request {
            let report = source.compare_report(&query);
            deliver_compare(report, &mut pending_compare, &mut on_compare);
        } else if landing.changes_usage() || maintained {
            redeliver_incomplete_compare(&mut source, &mut pending_compare, &mut on_compare);
        }
        let snapshot = source.snapshot();
        last_built = time.now();
        log_line!("{}", update_message(count, started.elapsed()));
        if snapshot != last {
            on_snapshot(snapshot.clone());
            last = snapshot;
        }
        peers.announce_own_view(&source);
        peers.apply_requests(&source, time.now());
        peers.refresh_all(&source, &last, time.now());
        if disconnected {
            return;
        }
    }
}

#[cfg(test)]
mod tests;
