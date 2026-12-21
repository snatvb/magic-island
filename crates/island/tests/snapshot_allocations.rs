use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use chrono::{DateTime, Duration, NaiveDate, Utc};
use std::collections::BTreeMap;

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::{Period, add_days, day_bounds};
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_island::{SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::{Ledger, LedgerDay, LedgerRow, LedgerSession, Memory};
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
const OPUS: &str = "claude-opus-5-5";
const MYSTERY: &str = "gateway/mystery-1";
const SESSIONS: usize = 3;
const MINUTES_BETWEEN_MESSAGES: i64 = 7;
const PAST_DAYS: i64 = 29;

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

fn empty_ledger() -> Ledger {
    Ledger::new(PriceTable::embedded().tiers(), Vec::new())
}

fn past_days() -> impl Iterator<Item = NaiveDate> {
    let today = now().date_naive();
    (1..=PAST_DAYS).map(move |back| add_days(today, -back))
}

fn ledger_row(session: usize, model: &str) -> LedgerRow {
    LedgerRow {
        provider: Provider::Claude,
        session: format!("p{session}"),
        model: model.to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: TokenUsage {
            input: 10_000,
            output: 1_000,
            ..TokenUsage::default()
        },
        unreported: TokenUsage::default(),
        reported_usd: 0.0,
    }
}

fn stored_ledger(sessions_per_day: usize, models: &[&str]) -> Ledger {
    let mut ledger = empty_ledger();
    for date in past_days() {
        let (start, end) = day_bounds(date, &Utc);
        let mut day = LedgerDay::empty(start, end);
        for session in 0..sessions_per_day {
            for model in models {
                day.rows.push(ledger_row(session, model));
            }
            day.sessions.push(LedgerSession {
                provider: Provider::Claude,
                id: format!("p{session}"),
                name: format!("past {session}"),
                model: Some(models[0].to_string()),
                last_activity: Some(start + Duration::hours(1)),
                hidden: false,
            });
        }
        ledger.insert(date, day);
    }
    ledger
}

fn cold_ledger(cold_sessions: usize) -> Ledger {
    let mut ledger = empty_ledger();
    let date = add_days(now().date_naive(), -1);
    let (start, end) = day_bounds(date, &Utc);
    let mut day = LedgerDay::empty(start, end);
    day.sessions = (0..cold_sessions)
        .map(|index| LedgerSession {
            provider: Provider::Claude,
            id: format!("c{index}"),
            name: "cold".to_string(),
            model: None,
            last_activity: Some(now() - Duration::days(2)),
            hidden: false,
        })
        .collect();
    ledger.insert(date, day);
    ledger
}

fn build_allocations(sessions: &[Session], period: Period, ledger: Option<&Ledger>) -> u64 {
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
                    ..Default::default()
                },
                now: now(),
                tz: &Utc,
                windows: SpeedWindows::default(),
                period,
                ledger,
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
        let short = build_allocations(&fleet(20), period, None);
        let long = build_allocations(&fleet(4_000), period, None);
        assert_eq!(
            long, short,
            "{period:?}: allocations per build_snapshot: {short} with 20 messages per session, {long} with 4000"
        );
    }
}

#[test]
fn snapshot_allocations_do_not_grow_with_stored_messages_under_a_stored_ledger() {
    let ledger = stored_ledger(40, &[HAIKU, SONNET]);
    for period in [Period::Today, Period::Days30] {
        let short = build_allocations(&fleet(20), period, Some(&ledger));
        let long = build_allocations(&fleet(4_000), period, Some(&ledger));
        assert_eq!(
            long, short,
            "{period:?} with a stored ledger: allocations per build_snapshot: {short} with 20 messages per session, {long} with 4000"
        );
    }
}

#[test]
fn month_scan_allocations_do_not_grow_with_ledger_rows() {
    let sessions = fleet(20);
    let one_model = stored_ledger(40, &[HAIKU]);
    let four_models = stored_ledger(40, &[HAIKU, SONNET, OPUS, MYSTERY]);
    let sparse = build_allocations(&sessions, Period::Today, Some(&one_model));
    let dense = build_allocations(&sessions, Period::Today, Some(&four_models));
    assert!(
        dense <= sparse + 32,
        "allocations per build_snapshot: {sparse} with 40 ledger rows per day, {dense} with 160"
    );
}

#[test]
fn cold_candidate_allocations_do_not_grow_with_cold_sessions() {
    let sessions = fleet(20);
    let extra_for_days30 = |cold_sessions: usize| {
        let ledger = cold_ledger(cold_sessions);
        let days30 = build_allocations(&sessions, Period::Days30, Some(&ledger));
        let today = build_allocations(&sessions, Period::Today, Some(&ledger));
        days30 as i64 - today as i64
    };
    let few = extra_for_days30(20);
    let many = extra_for_days30(400);
    assert!(
        many <= few + 4,
        "Days30 over Today: {few} with 20 cold sessions, {many} with 400"
    );
}
