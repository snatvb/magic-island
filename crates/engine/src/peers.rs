use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::{NaiveDate, TimeZone};

use magic_island_domain::period::UsagePeriod;
use magic_island_island::usage::UsageParts;
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_protocol::{DataEvent, ViewSettings};

use super::speed_tick::shown_speed_interval;
use super::{DataSource, PeerView};

mod shared;

pub trait PeerOutput: Send {
    fn own_view(&mut self, view: ViewSettings);
    fn limits(&mut self, peer: &str, limits: &[MachineLimits]);
    fn state(&mut self, peer: &str, snapshot: &IslandSnapshot);
    fn usage(&mut self, peer: &str, usage: &UsageParts);
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn with_peer_output(self, output: Box<dyn PeerOutput>) -> DataSource<Tz> {
        DataSource {
            peer_output: Some(output),
            ..self
        }
    }

    fn own_view(&self) -> ViewSettings {
        ViewSettings::of(&self.speed, self.prices.price_settings())
    }

    fn today(&self) -> NaiveDate {
        (self.clock)().with_timezone(&self.tz).date_naive()
    }
}

#[derive(PartialEq)]
struct Sent {
    day: NaiveDate,
    snapshot: IslandSnapshot,
}

struct Watcher {
    settings: ViewSettings,
    view: PeerView,
    sent: Option<Sent>,
    sent_limits: Option<Vec<MachineLimits>>,
    built: Instant,
}

impl Watcher {
    fn until_speed_tick(&self, now: Instant) -> Option<Duration> {
        let sent = self.sent.as_ref()?;
        let interval = shown_speed_interval(&self.view.switches, &sent.snapshot)?;
        Some(interval.saturating_sub(now.saturating_duration_since(self.built)))
    }
}

pub(super) struct Peers {
    output: Option<Box<dyn PeerOutput>>,
    wanted: bool,
    own_view: Option<ViewSettings>,
    requests: BTreeMap<String, Option<Box<ViewSettings>>>,
    usage_wishes: BTreeMap<String, UsagePeriod>,
    watchers: BTreeMap<String, Watcher>,
}

impl Peers {
    pub(super) fn new(output: Option<Box<dyn PeerOutput>>) -> Peers {
        Peers {
            output,
            wanted: false,
            own_view: None,
            requests: BTreeMap::new(),
            usage_wishes: BTreeMap::new(),
            watchers: BTreeMap::new(),
        }
    }

    pub(super) fn remember(&mut self, event: &DataEvent) {
        if self.output.is_none() {
            return;
        }
        match event {
            DataEvent::PeersWanted(wanted) => self.start_over(*wanted),
            DataEvent::PeerView { peer, view } if self.wanted => {
                if view.is_none() {
                    self.usage_wishes.remove(peer);
                }
                self.requests.insert(peer.clone(), view.clone());
            }
            DataEvent::PeerUsageRequested { peer, period } => {
                self.usage_wishes.insert(peer.clone(), *period);
            }
            _ => {}
        }
    }

    fn start_over(&mut self, wanted: bool) {
        self.wanted = wanted;
        self.own_view = None;
        self.requests.clear();
        self.usage_wishes.clear();
        self.watchers.clear();
    }

    pub(super) fn announce_own_view<Tz: TimeZone>(&mut self, source: &DataSource<Tz>) {
        let Some(output) = self.output.as_mut().filter(|_| self.wanted) else {
            return;
        };
        let view = source.own_view();
        if self.own_view.as_ref() != Some(&view) {
            self.own_view = Some(view.clone());
            output.own_view(view);
        }
    }

    pub(super) fn apply_requests<Tz: TimeZone>(&mut self, source: &DataSource<Tz>, now: Instant) {
        for (peer, request) in std::mem::take(&mut self.requests) {
            match request {
                Some(settings) => {
                    let watcher = Watcher {
                        view: source.peer_view(&settings),
                        settings: *settings,
                        sent: None,
                        sent_limits: None,
                        built: now,
                    };
                    self.watchers.insert(peer, watcher);
                }
                None => {
                    self.watchers.remove(&peer);
                }
            }
        }
        self.answer_usage_wishes(source);
    }

    fn answer_usage_wishes<Tz: TimeZone>(&mut self, source: &DataSource<Tz>) {
        let wishes = std::mem::take(&mut self.usage_wishes);
        let Some(output) = self.output.as_mut() else {
            return;
        };
        for (peer, period) in wishes {
            if let Some(watcher) = self.watchers.get(&peer) {
                let report = source.usage_report_for(&watcher.view, period);
                output.usage(&peer, &report.parts());
            }
        }
    }

    pub(super) fn until_speed_tick(&self, now: Instant) -> Option<Duration> {
        self.watchers
            .values()
            .filter_map(|watcher| watcher.until_speed_tick(now))
            .min()
    }

    pub(super) fn refresh_all<Tz: TimeZone>(
        &mut self,
        source: &DataSource<Tz>,
        own: &IslandSnapshot,
        now: Instant,
    ) {
        if self.watchers.is_empty() {
            return;
        }
        let own_view = source.own_view();
        self.refresh(
            source,
            now,
            |_| true,
            |watcher| {
                if watcher.settings == own_view {
                    own.clone()
                } else {
                    source.snapshot_for(&watcher.view)
                }
            },
        );
    }

    pub(super) fn refresh_ticking<Tz: TimeZone>(&mut self, source: &DataSource<Tz>, now: Instant) {
        self.refresh(
            source,
            now,
            |watcher| watcher.until_speed_tick(now) == Some(Duration::ZERO),
            |watcher| source.snapshot_for(&watcher.view),
        );
    }

    fn refresh<Tz: TimeZone>(
        &mut self,
        source: &DataSource<Tz>,
        now: Instant,
        due: impl Fn(&Watcher) -> bool,
        count: impl Fn(&Watcher) -> IslandSnapshot,
    ) {
        let Some(output) = self.output.as_mut().filter(|_| !self.watchers.is_empty()) else {
            return;
        };
        let day = source.today();
        let limits = source.shared_limits();
        for (peer, watcher) in &mut self.watchers {
            if !due(watcher) {
                continue;
            }
            if watcher.sent_limits.as_ref() != Some(&limits) {
                output.limits(peer, &limits);
                watcher.sent_limits = Some(limits.clone());
            }
            let state = Sent {
                day,
                snapshot: source.shared_part(count(watcher)),
            };
            watcher.built = now;
            if watcher.sent.as_ref() != Some(&state) {
                output.state(peer, &state.snapshot);
                watcher.sent = Some(state);
            }
        }
    }
}
