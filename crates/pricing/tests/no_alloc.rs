use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::hint::black_box;

use magic_island_pricing::{
    ModelPrice, PriceOverride, PriceSettings, PriceTable, Speed, Tier, TokenUsage,
};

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

fn above_threshold() -> TokenUsage {
    usage(150_000, 30_000, 5_000, 2_000, 1_000)
}

fn below_threshold() -> TokenUsage {
    usage(50_000, 10_000, 1_000, 500, 250)
}

fn at_threshold() -> TokenUsage {
    usage(100_000, 0, 0, 0, 0)
}

fn usage(
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write_5m: u64,
    cache_write_1h: u64,
) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m,
        cache_write_1h,
    }
}

fn linked(target: &str) -> PriceOverride {
    PriceOverride::Linked {
        model: target.to_string(),
    }
}

fn custom_tiered() -> PriceOverride {
    PriceOverride::from(ModelPrice {
        input: 3.0,
        output: 15.0,
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 100_000,
            price: ModelPrice {
                input: 6.0,
                output: 22.5,
                ..ModelPrice::default()
            },
        })),
        ..ModelPrice::default()
    })
}

fn routed_custom() -> PriceOverride {
    PriceOverride::from(ModelPrice {
        input: 7.0,
        output: 1.0,
        ..ModelPrice::default()
    })
}

fn table_with(prices: Vec<(&str, PriceOverride)>, groups: Vec<(&str, Vec<&str>)>) -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_price_settings(PriceSettings {
        prices: prices
            .into_iter()
            .map(|(id, price)| (id.to_string(), price))
            .collect::<BTreeMap<_, _>>(),
        groups: groups
            .into_iter()
            .map(|(name, members)| {
                (
                    name.to_string(),
                    members.into_iter().map(str::to_string).collect(),
                )
            })
            .collect(),
    });
    table
}

struct Scenario {
    table: PriceTable,
    model: &'static str,
    usage: TokenUsage,
}

fn scenario(table: PriceTable, model: &'static str, usage: TokenUsage) -> Scenario {
    Scenario {
        table,
        model,
        usage,
    }
}

fn grid() -> Vec<Scenario> {
    vec![
        scenario(
            PriceTable::embedded(),
            "claude-haiku-5-5",
            below_threshold(),
        ),
        scenario(
            PriceTable::embedded(),
            "claude-haiku-5-5",
            above_threshold(),
        ),
        scenario(PriceTable::embedded(), "claude-haiku-5-5", at_threshold()),
        scenario(PriceTable::embedded(), "claude-opus-5-5", above_threshold()),
        scenario(
            PriceTable::embedded(),
            "Anthropic/Claude-HAIKU-20260101",
            above_threshold(),
        ),
        scenario(
            PriceTable::embedded(),
            "Vendor/Claude-SONNET-9.1-Preview",
            below_threshold(),
        ),
        scenario(
            PriceTable::embedded(),
            "no-such-model-xyz",
            above_threshold(),
        ),
        scenario(PriceTable::embedded(), "<synthetic>", above_threshold()),
        scenario(
            table_with(vec![("my-custom", custom_tiered())], vec![]),
            "my-custom",
            above_threshold(),
        ),
        scenario(
            table_with(vec![("my-custom", custom_tiered())], vec![]),
            "my-custom",
            below_threshold(),
        ),
        scenario(
            table_with(vec![("my-link", linked("claude-haiku-5-5"))], vec![]),
            "my-link",
            above_threshold(),
        ),
        scenario(
            table_with(
                vec![("a", linked("b")), ("b", linked("claude-opus-5-5"))],
                vec![],
            ),
            "a",
            above_threshold(),
        ),
        scenario(
            table_with(vec![("a", linked("b")), ("b", linked("a"))], vec![]),
            "a",
            above_threshold(),
        ),
        scenario(
            table_with(vec![("acme/private", routed_custom())], vec![]),
            "private",
            below_threshold(),
        ),
        scenario(
            table_with(vec![], vec![("fleet", vec!["m1", "m2"])]),
            "m1",
            above_threshold(),
        ),
        scenario(
            table_with(
                vec![("fleet", linked("claude-opus-5-5"))],
                vec![("fleet", vec!["m1"])],
            ),
            "m1",
            above_threshold(),
        ),
        scenario(
            table_with(vec![("g", linked("x"))], vec![("g", vec!["x"])]),
            "x",
            above_threshold(),
        ),
    ]
}

fn assert_no_allocations<T>(label: &str, call: impl Fn() -> T) {
    black_box(call());
    let before = allocations();
    black_box(call());
    let delta = allocations() - before;
    assert_eq!(delta, 0, "{label}: {delta} heap allocations per call");
}

#[test]
fn price_calls_allocate_nothing_after_warm_up() {
    let zero = TokenUsage::default();
    for scenario in grid() {
        let table = &scenario.table;
        let model = scenario.model;
        let usage = &scenario.usage;
        let label = |call: &str| format!("{model} {call}");
        assert_no_allocations(&label("cost_with_report"), || {
            table.cost_with_report(model, usage, Speed::Standard, None)
        });
        assert_no_allocations(&label("cost_with_report reported"), || {
            table.cost_with_report(model, usage, Speed::Fast, Some(0.5))
        });
        assert_no_allocations(&label("cost_usd"), || {
            table.cost_usd(model, usage, Speed::Standard)
        });
        assert_no_allocations(&label("cost_usd fast"), || {
            table.cost_usd(model, usage, Speed::Fast)
        });
        assert_no_allocations(&label("long_context"), || table.long_context(model, usage));
        assert_no_allocations(&label("cost_of_row"), || {
            table.cost_of_row(model, usage, &zero, Speed::Standard, true, 0.25)
        });
        assert_no_allocations(&label("priced_by_user"), || table.priced_by_user(model));
    }
}
