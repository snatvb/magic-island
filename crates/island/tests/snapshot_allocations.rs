use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use chrono::{DateTime, Duration, Utc};
use std::collections::BTreeMap;

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::Period;
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_island::{SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::Memory;
use magic_island_pricing::{CacheReads, PriceTable, Speed, TokenUsage};
use magic_island_settings::{ShareWindow, SpeedWindows};

struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

fn record_allocation() {
    let _ = ALLOCATIONS.try_with(|count| count.set(count.get() + 1));
}

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record_allocation();
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        record_allocation();
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const NOW: &str = "2026-12-16T12:00:00Z";
const HAIKU: &str = "claude-haiku-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const SESSIONS: usize = 3;
const MINUTES_BETWEEN_MESSAGES: i64 = 7;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(NOW)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn fleet(messages_per_session: usize) -> Vec<Session> {
    (0..SESSIONS)
        .map(|session_index| {
            let mut session = Session::new(Provider::Claude, format!("s{session_index}"));
            let mut script = Script::default();
            for message in 0..messages_per_session {
                let model = if message % 2 == 0 { HAIKU } else { SONNET };
                session.apply_events(script.events(
                    &Lane::Main,
                    Step::Reply(Reply {
                        at: now() - Duration::minutes(message as i64 * MINUTES_BETWEEN_MESSAGES),
                        key: format!("m{message}"),
                        model: model.to_string(),
                        closes: true,
                        usage: TokenUsage {
                            input: 1_000 + message as u64,
                            output: 200,
                            ..TokenUsage::default()
                        },
                        speed: Speed::Standard,
                    }),
                ));
            }
            if session_index == 0 {
                session.apply_events(script.events(&Lane::Main, Step::Prompt { at: now() }));
            }
            session
        })
        .collect()
}

fn build_allocations(sessions: &[Session], period: Period) -> u64 {
    let prices = PriceTable::embedded();
    let limits = BTreeMap::from([(
        Provider::Claude,
        vec![
            LimitWindow {
                kind: LimitKind::FiveHour,
                used_percent: 20.0,
                window_minutes: 300,
                resets_at: Some(now() + Duration::hours(2)),
            },
            LimitWindow {
                kind: LimitKind::SevenDay,
                used_percent: 40.0,
                window_minutes: 10_080,
                resets_at: Some(now() + Duration::days(3)),
            },
        ],
    )]);
    let build = || {
        build_snapshot(
            sessions.iter(),
            SnapshotInput {
                links: &[],
                prices: &prices,
                limits: SnapshotLimits {
                    by_provider: &limits,
                    rings_from: Some(Provider::Claude),
                    share_window: ShareWindow::Week,
                },
                now: now(),
                tz: &Utc,
                windows: SpeedWindows::default(),
                period,
                ledger: None,
                memory: Memory::empty(),
                cache_reads: CacheReads::default(),
            },
        )
    };
    black_box(build());
    let before = allocations();
    let snapshot = build();
    let delta = allocations() - before;
    black_box(snapshot);
    delta
}

#[test]
fn snapshot_allocations_do_not_grow_with_stored_messages() {
    for period in [
        Period::Today,
        Period::Hours24,
        Period::Days7,
        Period::Days30,
    ] {
        let short = build_allocations(&fleet(20), period);
        let long = build_allocations(&fleet(4_000), period);
        assert_eq!(
            long, short,
            "{period:?}: allocations per build_snapshot: {short} with 20 messages per session, {long} with 4000"
        );
    }
}
