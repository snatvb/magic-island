use super::*;
use magic_island_pricing::PriceOverride;

fn linked_sonnet(target: &str) -> PriceTable {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        BTreeMap::from([(
            SONNET.to_string(),
            PriceOverride::Linked {
                model: target.to_string(),
            },
        )])
        .into(),
    );
    prices
}

fn sonnet_row() -> LedgerRow {
    let tokens = usage(1_000_000, 0, 1_000_000, 0, 0);
    ledger_row(Provider::Claude, SONNET, tokens, tokens, 0.0, false)
}

fn breakdown(prices: &PriceTable) -> (f64, f64, f64, f64) {
    let report = stored_report(prices, vec![sonnet_row()]);
    (
        report.usd,
        report.cost_by_type.input + report.cost_by_type.cache_read,
        report.cost_by_type.agent_reported,
        report.cache_savings_usd,
    )
}

#[test]
fn a_model_linked_to_a_free_model_has_a_zero_breakdown() {
    let (usd, pieces, _, savings) = breakdown(&linked_sonnet("<synthetic>"));
    assert!(within(usd, 0.0), "usd {usd}");
    assert!(within(pieces, usd), "pieces {pieces} vs usd {usd}");
    assert!(within(savings, 0.0), "savings {savings}");
}

#[test]
fn a_broken_link_on_a_builtin_model_has_a_zero_breakdown() {
    let (usd, pieces, _, savings) = breakdown(&linked_sonnet("gone-model"));
    assert!(within(usd, 0.0), "usd {usd}");
    assert!(within(pieces, usd), "pieces {pieces} vs usd {usd}");
    assert!(within(savings, 0.0), "savings {savings}");
}

#[test]
fn a_linked_model_breakdown_matches_its_total() {
    let (usd, pieces, _, _) = breakdown(&linked_sonnet("claude-opus-5-5"));
    assert!(within(usd, 4.0 + 0.2), "usd {usd}");
    assert!(within(pieces, usd), "pieces {pieces} vs usd {usd}");
}

fn tiered_report(model: &str, prices: &PriceTable) -> (f64, f64, f64) {
    let tokens = usage(500_000, 0, 500_000, 0, 0);
    let row = ledger_row(Provider::Claude, model, tokens, tokens, 0.0, false);
    let report = stored_report(prices, vec![row]);
    (
        report.usd,
        report.cost_by_type.input + report.cost_by_type.cache_read,
        report.cache_savings_usd,
    )
}

#[test]
fn a_link_to_a_tiered_model_below_its_tier_breaks_down_like_the_target() {
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(
        BTreeMap::from([(
            "local/qwen".to_string(),
            PriceOverride::Linked {
                model: HAIKU.to_string(),
            },
        )])
        .into(),
    );
    let target = tiered_report(HAIKU, &prices);
    let linked = tiered_report("local/qwen", &prices);
    assert!(within(linked.0, target.0), "usd {linked:?} vs {target:?}");
    assert!(
        within(linked.1, target.1),
        "pieces {linked:?} vs {target:?}"
    );
    assert!(
        within(linked.2, target.2),
        "savings {linked:?} vs {target:?}"
    );
}
