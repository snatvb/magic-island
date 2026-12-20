use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use chrono::{DateTime, Duration, TimeZone, Utc};
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_ledger::DayTotals;
use magic_island_pricing::{PriceTable, Speed, TokenUsage};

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

const DAY_START: &str = "2026-11-30T00:00:00Z";
const HAIKU: &str = "claude-haiku-5-5";
const SONNET: &str = "claude-sonnet-5-5";

fn day_start() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(DAY_START)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

struct Profile {
    model: &'static str,
    speed: Speed,
    input: u64,
}

const PROFILES: [Profile; 4] = [
    Profile {
        model: HAIKU,
        speed: Speed::Standard,
        input: 1_000,
    },
    Profile {
        model: HAIKU,
        speed: Speed::Standard,
        input: 120_000,
    },
    Profile {
        model: SONNET,
        speed: Speed::Fast,
        input: 1_000,
    },
    Profile {
        model: SONNET,
        speed: Speed::Standard,
        input: 2_000,
    },
];

fn session_with_answers(count: usize) -> Session {
    let mut session = Session::new(Provider::Claude, "s1".to_string());
    let mut script = Script::default();
    for index in 0..count {
        let profile = &PROFILES[index % PROFILES.len()];
        session.apply_events(script.events(
            &Lane::Main,
            Step::Reply(Reply {
                at: day_start() + Duration::seconds(index as i64),
                key: format!("msg_{index}"),
                model: profile.model.to_string(),
                closes: false,
                usage: TokenUsage {
                    input: profile.input,
                    ..TokenUsage::default()
                },
                speed: profile.speed,
            }),
        ));
    }
    session
}

fn add_allocations(session: &Session, prices: &PriceTable) -> u64 {
    let start = day_start();
    let end = Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap();
    let before = allocations();
    let mut totals = DayTotals::new(start, end);
    totals.add(std::iter::once(session), prices);
    let delta = allocations() - before;
    black_box(totals);
    delta
}

#[test]
fn add_allocates_per_row_not_per_answer() {
    let prices = PriceTable::embedded();
    let few = session_with_answers(10);
    let many = session_with_answers(5_000);
    black_box(add_allocations(&few, &prices));
    let few_allocations = add_allocations(&few, &prices);
    let many_allocations = add_allocations(&many, &prices);
    assert_eq!(
        many_allocations, few_allocations,
        "10 answers: {few_allocations} allocations, 5000 answers: {many_allocations}"
    );
}
