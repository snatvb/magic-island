use std::collections::BTreeMap;

use chrono::TimeZone;

use magic_island_domain::limits::{LimitWindow, most_spent};
use magic_island_domain::period::memory_floor;
use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::Memory;
use magic_island_settings::{LIMITS_FROM, LimitsFrom, PERIOD, RING_CACHE_READS, SHARE_WINDOW};

use super::DataSource;

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn snapshot(&self) -> IslandSnapshot {
        let links = self.t3.as_ref().map_or(&[][..], |part| &part.links);
        let now = (self.clock)();
        let memory = Memory {
            since: self
                .memory_since
                .unwrap_or_else(|| memory_floor(now, &self.tz)),
            whole: self.memory_whole(),
        };
        let limits = self.shown_limits(&self.limits);
        let problems = self.shown_limits(&self.limit_problems);
        let ledger = self.ledger.as_ref().map(|ledger| {
            let dates = self.provisional_dates(ledger, memory, now);
            self.shown_ledger(self.with_provisional_days(ledger, &dates))
        });
        build_snapshot(
            self.shown_sessions(),
            SnapshotInput {
                links,
                prices: &self.prices,
                limits: SnapshotLimits {
                    by_provider: &limits,
                    problems: &problems,
                    rings_from: rings_provider(&limits, self.speed.choices().get(&LIMITS_FROM)),
                    share_window: self.speed.choices().get(&SHARE_WINDOW),
                },
                now,
                tz: &self.tz,
                windows: self.speed.windows(),
                period: self.speed.choices().get(&PERIOD),
                ledger: ledger.as_deref(),
                memory,
                cache_reads: self.speed.choices().get(&RING_CACHE_READS),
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
