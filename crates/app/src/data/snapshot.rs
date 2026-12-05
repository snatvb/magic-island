use chrono::TimeZone;

use magic_island_core::island::{
    IslandSnapshot, Memory, SnapshotInput, build_snapshot, fill_month,
};
use magic_island_core::period::memory_floor;

use super::DataSource;

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn snapshot(&self) -> IslandSnapshot {
        let sessions = self.sessions();
        let links = self.t3.as_ref().map_or(&[][..], |part| &part.links);
        let now = (self.clock)();
        let mut snapshot = build_snapshot(
            sessions,
            SnapshotInput {
                links,
                prices: &self.prices,
                limits: &self.limits,
                now,
                tz: &self.tz,
                windows: self.speed.windows(),
                period: self.speed.period(),
            },
        );
        if let Some(ledger) = self.ledger.as_ref() {
            let memory = Memory {
                since: self
                    .memory_since
                    .unwrap_or_else(|| memory_floor(now, &self.tz)),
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
            snapshot.apply_month_pill();
        }
        snapshot
    }
}
