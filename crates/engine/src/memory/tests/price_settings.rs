use super::provisional::opus_price;
use super::*;
use crate::tests::{TempRoot, dated_session, epoch, movable_clock, utc, within};
use magic_island_domain::period::{UsagePeriod, memory_floor};
use magic_island_ledger::Ledger;
use magic_island_pricing::PriceTable;

#[test]
fn a_price_change_with_the_same_tiers_keeps_the_stored_days() {
    let root = TempRoot::new("price-same-tiers");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc("2026-12-02T12:00:00Z");
    let (_, clock) = movable_clock(now);
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(opus_price(None).into());
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(prices.tiers(), Vec::new()),
        memory_since: memory_floor(now, &Utc),
    });
    source.set_price_settings(opus_price(None).into());
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    assert!(source.usage_report(UsagePeriod::Days30).complete);

    source.set_price_settings(opus_price(None).into());
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(
        !report.ledger.recounting,
        "a price change with the same tiers recounted the stored days"
    );
    assert!(report.complete);
    assert!(within(report.usd, 1.0), "{}", report.usd);
}
