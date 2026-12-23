use std::collections::BTreeMap;

use chrono::TimeZone;

use magic_island_domain::limits::{LimitWindow, most_spent};
use magic_island_domain::period::memory_floor;
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::Memory;
use magic_island_pricing::PriceTable;
use magic_island_protocol::{SpeedWindowSwitches, ViewSettings};
use magic_island_settings::{LIMITS_FROM, LimitsFrom, PERIOD, RING_CACHE_READS, SHARE_WINDOW};

use super::DataSource;
use super::shown::{shown_ledger, shown_limits};

pub struct PeerView {
    pub(super) switches: SpeedWindowSwitches,
    pub(super) prices: PriceTable,
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn snapshot(&self) -> IslandSnapshot {
        self.snapshot_with(&self.speed, &self.prices)
    }

    pub fn peer_view(&self, settings: &ViewSettings) -> PeerView {
        let mut prices = self.prices.clone();
        prices.set_price_settings(settings.prices.clone());
        PeerView {
            switches: settings.switches(),
            prices,
        }
    }

    pub fn snapshot_for(&self, view: &PeerView) -> IslandSnapshot {
        self.snapshot_with(&view.switches, &view.prices)
    }

    fn snapshot_with(&self, switches: &SpeedWindowSwitches, prices: &PriceTable) -> IslandSnapshot {
        let links = self.t3.as_ref().map_or(&[][..], |part| &part.links);
        let now = (self.clock)();
        let memory = Memory {
            since: self
                .memory_since
                .unwrap_or_else(|| memory_floor(now, &self.tz)),
            whole: self.memory_whole(),
        };
        let limits = shown_limits(&self.limits, switches);
        let problems = shown_limits(&self.limit_problems, switches);
        let ledger = self.ledger.as_ref().map(|ledger| {
            let dates = self.provisional_dates(ledger, memory, now);
            shown_ledger(self.with_provisional_days(ledger, &dates), switches)
        });
        build_snapshot(
            self.shown_sessions(switches),
            SnapshotInput {
                links,
                prices,
                limits: SnapshotLimits {
                    by_provider: &limits,
                    problems: &problems,
                    rings_from: rings_provider(&limits, switches.choices().get(&LIMITS_FROM)),
                    share_window: switches.choices().get(&SHARE_WINDOW),
                },
                now,
                tz: &self.tz,
                windows: switches.windows(),
                period: switches.choices().get(&PERIOD),
                ledger: ledger.as_deref(),
                memory,
                cache_reads: switches.choices().get(&RING_CACHE_READS),
            },
        )
    }
}

fn rings_provider(
    limits: &BTreeMap<Provider, Vec<LimitWindow>>,
    source: LimitsFrom,
) -> Option<Provider> {
    chosen_provider(limits, source).or_else(|| most_spent_provider(limits))
}

fn chosen_provider(
    limits: &BTreeMap<Provider, Vec<LimitWindow>>,
    source: LimitsFrom,
) -> Option<Provider> {
    let provider = source.provider()?;
    let windows = limits.get(&provider)?;
    (!windows.is_empty()).then_some(provider)
}

fn most_spent_provider(limits: &BTreeMap<Provider, Vec<LimitWindow>>) -> Option<Provider> {
    let mut shown: Option<(f64, Provider)> = None;
    for (provider, windows) in limits {
        let spent = most_spent(windows).map_or(f64::NEG_INFINITY, |window| window.used_percent);
        if shown.is_none_or(|(top, _)| spent > top) {
            shown = Some((spent, *provider));
        }
    }
    shown.map(|(_, provider)| provider)
}
