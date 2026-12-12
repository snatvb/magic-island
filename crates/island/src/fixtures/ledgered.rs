use crate::*;
use magic_island_domain::period::Period;
use magic_island_ledger::{Ledger, Memory};
use magic_island_settings::SpeedWindows;

use super::{share_prices, tz, utc};

pub(crate) fn ledgered_in(
    sessions: &[Session],
    ledger: Option<&Ledger>,
    memory: Memory,
    now: &str,
    period: Period,
) -> IslandSnapshot {
    ledgered_reads(sessions, ledger, memory, now, period, CacheReads::default())
}

pub(crate) fn ledgered_reads(
    sessions: &[Session],
    ledger: Option<&Ledger>,
    memory: Memory,
    now: &str,
    period: Period,
    cache_reads: CacheReads,
) -> IslandSnapshot {
    build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices: &share_prices(),
            limits: SnapshotLimits::default(),
            now: utc(now),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period,
            ledger,
            memory,
            cache_reads,
        },
    )
}

pub(crate) fn month_snapshot(
    sessions: &[Session],
    ledger: Option<&Ledger>,
    memory: Memory,
    now: &str,
) -> IslandSnapshot {
    ledgered_in(sessions, ledger, memory, now, Period::Days30)
}
