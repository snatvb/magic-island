use chrono::TimeZone;

use magic_island_core::island::{IslandSnapshot, Memory, SnapshotInput, build_snapshot};
use magic_island_core::period::memory_floor;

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
                limits: &self.limits,
                now,
                tz: &self.tz,
                windows: self.speed.windows(),
                period: self.speed.period(),
                ledger: ledger.as_deref(),
                memory,
            },
        )
    }
}
