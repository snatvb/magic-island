use chrono::TimeZone;

use magic_island_core::island::{IslandSnapshot, Memory, SnapshotInput, build_snapshot};
use magic_island_core::limits::{LimitWindow, most_spent};
use magic_island_core::period::memory_floor;
use magic_island_core::settings::LimitsFrom;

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
        let ledger = self.ledger.as_ref().map(|ledger| {
            let dates = self.provisional_dates(ledger, memory, now);
            self.with_provisional_days(ledger, &dates)
        });
        build_snapshot(
            self.sessions(),
            SnapshotInput {
                links,
                prices: &self.prices,
                limits: self.shown_limits(self.speed.limits_from()),
                now,
                tz: &self.tz,
                windows: self.speed.windows(),
                period: self.speed.period(),
                ledger: ledger.as_deref(),
                memory,
            },
        )
    }

    fn shown_limits(&self, source: LimitsFrom) -> &[LimitWindow] {
        self.chosen_limits(source)
            .unwrap_or_else(|| self.most_spent_limits())
    }

    fn chosen_limits(&self, source: LimitsFrom) -> Option<&[LimitWindow]> {
        let windows = self.limits.get(&source.provider()?)?;
        (!windows.is_empty()).then_some(windows.as_slice())
    }

    fn most_spent_limits(&self) -> &[LimitWindow] {
        let mut shown: Option<(f64, &[LimitWindow])> = None;
        for windows in self.limits.values() {
            let spent = most_spent(windows).map_or(f64::NEG_INFINITY, |window| window.used_percent);
            if shown.is_none_or(|(top, _)| spent > top) {
                shown = Some((spent, windows));
            }
        }
        shown.map_or(&[][..], |(_, windows)| windows)
    }
}
