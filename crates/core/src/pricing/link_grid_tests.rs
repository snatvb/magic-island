use super::override_tests::{flat, tiered};
use super::tests::{priced, usage};
use super::*;

fn u_below() -> TokenUsage {
    usage(50_000, 10_000, 1_000, 500, 250)
}

fn u_above() -> TokenUsage {
    usage(150_000, 30_000, 5_000, 2_000, 1_000)
}

fn u_unreported() -> TokenUsage {
    usage(7_000, 3_000, 400, 0, 0)
}

fn u_at(threshold: u64, delta: i64) -> TokenUsage {
    usage((threshold as i64 + delta).max(0) as u64, 0, 0, 0, 0)
}

fn lnk(pairs: &[(&str, &str)]) -> BTreeMap<String, PriceOverride> {
    pairs
        .iter()
        .map(|(model, target)| {
            (
                model.to_string(),
                PriceOverride::Linked {
                    model: target.to_string(),
                },
            )
        })
        .collect()
}

struct Target {
    name: &'static str,
    overrides: BTreeMap<String, PriceOverride>,
    x: &'static str,
    threshold: u64,
}

fn with_link(
    mut overrides: BTreeMap<String, PriceOverride>,
    target: &str,
) -> BTreeMap<String, PriceOverride> {
    overrides.insert(
        "m".to_string(),
        PriceOverride::Linked {
            model: target.to_string(),
        },
    );
    overrides
}

fn targets() -> Vec<Target> {
    vec![
        Target {
            name: "builtin-tiered-haiku",
            overrides: with_link(BTreeMap::new(), "claude-haiku-5-5"),
            x: "claude-haiku-5-5",
            threshold: 100_000,
        },
        Target {
            name: "builtin-fast-opus",
            overrides: with_link(BTreeMap::new(), "claude-opus-5-5"),
            x: "claude-opus-5-5",
            threshold: 100_000,
        },
        Target {
            name: "family-sonnet-9",
            overrides: with_link(BTreeMap::new(), "claude-sonnet-9"),
            x: "claude-sonnet-9",
            threshold: 100_000,
        },
        Target {
            name: "routed-custom",
            overrides: with_link(flat("gateway/my-model", 3.0), "my-model"),
            x: "my-model",
            threshold: 100_000,
        },
        Target {
            name: "custom-tiered",
            overrides: with_link(tiered("tiered-x", 1.0, 50_000, 3.0), "tiered-x"),
            x: "tiered-x",
            threshold: 50_000,
        },
        Target {
            name: "custom-flat",
            overrides: with_link(flat("flat-x", 2.0), "flat-x"),
            x: "flat-x",
            threshold: 100_000,
        },
        Target {
            name: "free",
            overrides: with_link(BTreeMap::new(), "<synthetic>"),
            x: "<synthetic>",
            threshold: 100_000,
        },
        Target {
            name: "unknown",
            overrides: with_link(BTreeMap::new(), "gone-model"),
            x: "gone-model",
            threshold: 100_000,
        },
        Target {
            name: "chain-2",
            overrides: lnk(&[("m", "b"), ("b", "claude-opus-5-5")]),
            x: "b",
            threshold: 100_000,
        },
        Target {
            name: "chain-3",
            overrides: lnk(&[("m", "b"), ("b", "c"), ("c", "claude-opus-5-5")]),
            x: "b",
            threshold: 100_000,
        },
        Target {
            name: "cycle-2",
            overrides: lnk(&[("m", "n"), ("n", "m")]),
            x: "n",
            threshold: 100_000,
        },
        Target {
            name: "self-link",
            overrides: lnk(&[("m", "m")]),
            x: "m",
            threshold: 100_000,
        },
        Target {
            name: "broken-entry",
            overrides: lnk(&[("m", "x"), ("x", "gone-model")]),
            x: "x",
            threshold: 100_000,
        },
    ]
}

fn table_for(target: &Target) -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_overrides(target.overrides.clone());
    table
}

fn expected_lookup(table: &PriceTable, x: &str, u: &TokenUsage) -> PriceLookup {
    match table.lookup(x, u) {
        PriceLookup::Priced { price, .. } => PriceLookup::Priced {
            price,
            source: PriceSource::Override,
        },
        other => other,
    }
}

fn expected_row_cost(
    table: &PriceTable,
    x: &str,
    tokens: &TokenUsage,
    speed: Speed,
    long_context: bool,
    reported: f64,
) -> f64 {
    match table.resolve(x) {
        Resolved::Free => 0.0,
        Resolved::Miss => reported,
        Resolved::Override { price } => price.tier_price(long_context).subtotal(tokens),
        Resolved::Linked {
            target: Linked::Custom { price },
        } => price.tier_price(long_context).subtotal(tokens),
        Resolved::Linked {
            target: Linked::Builtin { entry },
        } => cost_of_entry(entry, tokens, speed, long_context),
        Resolved::Linked {
            target: Linked::Free,
        } => 0.0,
        Resolved::Table { entry, .. } => cost_of_entry(entry, tokens, speed, long_context),
    }
}

fn expected_report_cost(
    table: &PriceTable,
    x: &str,
    u: &TokenUsage,
    speed: Speed,
    reported: Option<f64>,
) -> Option<f64> {
    match table.resolve(x) {
        Resolved::Free => Some(0.0),
        Resolved::Miss => match reported {
            Some(value) if value > 0.0 => Some(value),
            _ => None,
        },
        _ => table.cost_usd(x, u, speed),
    }
}

pub(super) fn check<T>(row: &str, expected: T, actual: T)
where
    T: PartialEq + std::fmt::Debug,
{
    assert_eq!(
        expected, actual,
        "grid row {row}: expected {expected:?}, got {actual:?}"
    );
}

#[test]
fn the_cost_grid_matches_the_link_rules() {
    for target in targets() {
        let table = table_for(&target);
        let (x, name) = (target.x, target.name);

        check(
            &format!("{name}: lookup below"),
            expected_lookup(&table, x, &u_below()),
            table.lookup("m", &u_below()),
        );
        check(
            &format!("{name}: lookup above"),
            expected_lookup(&table, x, &u_above()),
            table.lookup("m", &u_above()),
        );

        for (speed, speed_name) in [(Speed::Standard, "standard"), (Speed::Fast, "fast")] {
            for (usage_, cell) in [(&u_below(), "below"), (&u_above(), "above")] {
                check(
                    &format!("{name}: cost_usd {cell} {speed_name}"),
                    table.cost_usd(x, usage_, speed),
                    table.cost_usd("m", usage_, speed),
                );
            }
        }

        let row_cells = [
            (true, 0.0, &TokenUsage::default(), "lc-on rep-0 unrep-0"),
            (false, 42.0, &u_unreported(), "lc-off rep-42 unrep-7k"),
            (true, 42.0, &u_unreported(), "lc-on rep-42 unrep-7k"),
            (false, 0.0, &TokenUsage::default(), "lc-off rep-0 unrep-0"),
        ];
        for (long_context, reported, unreported, cell) in row_cells {
            check(
                &format!("{name}: cost_of_row {cell}"),
                expected_row_cost(
                    &table,
                    x,
                    &u_above(),
                    Speed::Standard,
                    long_context,
                    reported,
                ),
                table.cost_of_row(
                    "m",
                    &u_above(),
                    unreported,
                    Speed::Standard,
                    long_context,
                    reported,
                ),
            );
        }

        for (reported, cell) in [
            (None, "report-none"),
            (Some(0.0), "report-0"),
            (Some(42.0), "report-42"),
        ] {
            check(
                &format!("{name}: cost_with_report {cell}"),
                expected_report_cost(&table, x, &u_above(), Speed::Standard, reported),
                table.cost_with_report("m", &u_above(), Speed::Standard, reported),
            );
        }

        for (delta, cell) in [(-1, "thr-1"), (0, "thr"), (1, "thr+1")] {
            let u = u_at(target.threshold, delta);
            check(
                &format!("{name}: long_context {cell}"),
                table.long_context(x, &u),
                table.long_context("m", &u),
            );
        }

        check(
            &format!("{name}: tiers"),
            table.tiers().get(x).copied(),
            table.tiers().get("m").copied(),
        );
    }
}

#[test]
fn the_cost_grid_pins_absolute_values() {
    let million = usage(1_000_000, 0, 0, 0, 0);
    let opus = table_for(&targets()[1]);
    check(
        "opus: standard",
        Some(4.0),
        opus.cost_usd("m", &million, Speed::Standard),
    );
    check(
        "opus: fast",
        Some(8.0),
        opus.cost_usd("m", &million, Speed::Fast),
    );
    check(
        "opus: row fast",
        8.0,
        opus.cost_of_row(
            "m",
            &million,
            &TokenUsage::default(),
            Speed::Fast,
            false,
            0.0,
        ),
    );

    let haiku = table_for(&targets()[0]);
    check(
        "haiku: below tier",
        Some(0.005),
        haiku.cost_usd("m", &usage(50_000, 0, 0, 0, 0), Speed::Standard),
    );
    check(
        "haiku: above tier",
        Some(0.5),
        haiku.cost_usd("m", &million, Speed::Standard),
    );

    let family = table_for(&targets()[2]);
    check(
        "sonnet-9: family price",
        Some(2.0),
        family.cost_usd("m", &million, Speed::Standard),
    );

    let routed = table_for(&targets()[3]);
    check(
        "routed: custom price",
        Some(3.0),
        routed.cost_usd("m", &million, Speed::Standard),
    );

    let free = table_for(&targets()[6]);
    check(
        "free: zero",
        Some(0.0),
        free.cost_usd("m", &million, Speed::Standard),
    );

    for index in [7, 10, 11, 12] {
        let broken = table_for(&targets()[index]);
        check(
            &format!("{}: broken cost", targets()[index].name),
            None::<f64>,
            broken.cost_usd("m", &million, Speed::Standard),
        );
    }
}

#[test]
fn the_grid_helpers_agree_with_the_existing_link_tests() {
    let mut table = PriceTable::embedded();
    let mut overrides = flat("x", 2.0);
    overrides.insert(
        "a".to_string(),
        PriceOverride::Linked {
            model: "x".to_string(),
        },
    );
    table.set_overrides(overrides);
    let (price, source) = priced(table.lookup("a", &u_above()));
    check("helper: source", PriceSource::Override, source);
    check("helper: price", 2.0, price.input);
}
