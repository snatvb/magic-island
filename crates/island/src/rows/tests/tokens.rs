use std::collections::BTreeSet;

use crate::fixtures::{
    OPUS, assistant, dollars, finished, full_ledger, ledgered_reads, link, linked, month_snapshot,
    prices, push, push_subagent, running, token_sum, tokens, tz, utc, within,
};
use crate::rows::*;
use crate::*;
use chrono::TimeDelta;
use magic_island_domain::period::Period;
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, SessionEvent};
use magic_island_domain::turn::TurnEvent;
use magic_island_ledger::{LedgerDay, LedgerRow, LedgerSession};
use magic_island_pricing::CacheReads;
use magic_island_pricing::{Speed, TokenUsage};
use magic_island_settings::ShareWindow;

const WORK: u64 = 10_500;
const PROCESSED: u64 = 1_010_500;

mod children;
mod counting;
mod month_rows;

fn answer(at: DateTime<Utc>, key: &str, usage: TokenUsage) -> Step {
    Step::Reply(Reply {
        at,
        key: key.to_string(),
        model: OPUS.to_string(),
        closes: false,
        usage,
        speed: Speed::Standard,
    })
}

fn session_with(id: &str, answers: &[(DateTime<Utc>, TokenUsage)]) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    let mut script = Script::default();
    for (index, (at, usage)) in answers.iter().enumerate() {
        push(
            &mut session,
            &mut script,
            [
                Step::Prompt {
                    at: *at - TimeDelta::seconds(1),
                },
                answer(*at, &format!("msg_{index}"), *usage),
            ],
        );
    }
    session
}

fn snapshot_reads(
    sessions: &[Session],
    now: &str,
    period: Period,
    cache_reads: CacheReads,
    share_window: ShareWindow,
) -> IslandSnapshot {
    let table = prices();
    let zone = tz(0);
    let limits = SnapshotLimits {
        share_window,
        ..SnapshotLimits::default()
    };
    build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices: &table,
            limits,
            now: utc(now),
            tz: &zone,
            windows: SpeedWindows::default(),
            period,
            ledger: None,
            memory: Memory::empty(),
            cache_reads,
        },
    )
}

fn row<'a>(snapshot: &'a IslandSnapshot, id: &str) -> &'a SessionRow {
    snapshot
        .rows
        .iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("no row {id} in {:?}", snapshot.rows))
}
