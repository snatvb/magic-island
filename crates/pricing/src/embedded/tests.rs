use crate::{PriceLookup, PriceSource, PriceTable, Speed, TokenUsage};

const MILLION: u64 = 1_000_000;

enum Expected {
    Priced { usd: f64, source: PriceSource },
    Unknown,
}

struct Case {
    model: &'static str,
    usage: TokenUsage,
    speed: Speed,
    expected: Expected,
}

fn assert_priced(table: &PriceTable, case: &Case, usd: f64, source: PriceSource) {
    let PriceLookup::Priced { source: actual, .. } = table.lookup(case.model, &case.usage) else {
        panic!("{}: expected a priced lookup", case.model);
    };
    assert_eq!(actual, source, "{}", case.model);
    let cost = table.cost_usd(case.model, &case.usage, case.speed);
    assert!(
        cost.is_some_and(|cost| (cost - usd).abs() < 1e-9),
        "{}: cost {cost:?}, expected {usd}",
        case.model
    );
}

fn assert_unknown(table: &PriceTable, case: &Case) {
    assert!(
        matches!(table.lookup(case.model, &case.usage), PriceLookup::Unknown),
        "{}: expected an unknown lookup",
        case.model
    );
    assert!(
        table
            .cost_usd(case.model, &case.usage, case.speed)
            .is_none()
    );
}

#[test]
fn every_shipped_model_and_tier_sets_all_three_cache_rates() {
    let table = PriceTable::embedded();
    for model in table.builtin_models() {
        let PriceLookup::Priced { price, .. } = table.builtin_lookup(&model) else {
            panic!("{model}: a built-in model must be priced");
        };
        assert!(price.cache_read.is_some(), "{model}: cache_read");
        assert!(price.cache_write_5m.is_some(), "{model}: cache_write_5m");
        assert!(price.cache_write_1h.is_some(), "{model}: cache_write_1h");
        if let Some(tier) = table.builtin_tier(&model) {
            assert!(tier.price.cache_read.is_some(), "{model}: tier cache_read");
            assert!(
                tier.price.cache_write_5m.is_some(),
                "{model}: tier cache_write_5m"
            );
            assert!(
                tier.price.cache_write_1h.is_some(),
                "{model}: tier cache_write_1h"
            );
        }
    }
}

#[test]
fn embedded_openai_prices() {
    let table = PriceTable::embedded();
    let cases = [
        Case {
            model: "gpt-6.2-sol",
            usage: TokenUsage {
                input: 100_000,
                output: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 10.20,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "gpt-6.1-sol",
            usage: TokenUsage {
                cache_read: 100_000,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 0.01,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "gpt-6.2-sol",
            usage: TokenUsage {
                input: 300_000,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 1.20,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "gpt-6.2-sol",
            usage: TokenUsage {
                output: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Fast,
            expected: Expected::Priced {
                usd: 20.0,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "gpt-6.3-sol",
            usage: TokenUsage {
                input: 100_000,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 0.20,
                source: PriceSource::Family,
            },
        },
        Case {
            model: "openai/gpt-6-sol",
            usage: TokenUsage {
                input: 100_000,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 0.20,
                source: PriceSource::Family,
            },
        },
        Case {
            model: "upstage/solar-pro-2",
            usage: TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Unknown,
        },
        Case {
            model: "console-coder",
            usage: TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Unknown,
        },
        Case {
            model: "codex-auto-review",
            usage: TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Unknown,
        },
        Case {
            model: "claude-opus-5-5",
            usage: TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 4.0,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "gemini-4-hydrogen",
            usage: TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 1.5,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "grok-4.7",
            usage: TokenUsage {
                output: MILLION,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 6.0,
                source: PriceSource::Exact,
            },
        },
        Case {
            model: "grok-4.7",
            usage: TokenUsage {
                input: 250_000,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
            expected: Expected::Priced {
                usd: 1.0,
                source: PriceSource::Exact,
            },
        },
    ];
    for case in &cases {
        match case.expected {
            Expected::Priced { usd, source } => assert_priced(&table, case, usd, source),
            Expected::Unknown => assert_unknown(&table, case),
        }
    }
}
