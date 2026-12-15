use super::*;

#[test]
fn fits_requires_the_same_version_tiers_and_filters() {
    let prices = PriceTable::embedded();
    let tiers = prices.tiers();
    let filters = vec!["proj-a".to_string()];
    let mut ledger = Ledger::new(tiers.clone(), filters.clone());
    assert!(ledger.fits(&tiers, &filters));
    assert!(!ledger.fits(&BTreeMap::new(), &filters));
    assert!(!ledger.fits(&BTreeMap::from([(HAIKU.to_string(), 200_000)]), &filters));
    assert!(!ledger.fits(&tiers, &Vec::new()));
    assert!(!ledger.fits(&tiers, &["proj-b".to_string()]));
    ledger.version += 1;
    assert!(!ledger.fits(&tiers, &filters));
}

#[test]
fn a_user_tier_joins_the_tier_map_and_stops_an_older_ledger_from_fitting() {
    let mut prices = PriceTable::embedded();
    let base = ModelPrice {
        input: 1.0,
        output: 2.0,
        ..ModelPrice::default()
    };
    prices.set_price_settings(BTreeMap::from([(QWEN.to_string(), base.clone().into())]).into());
    let ledger = Ledger::new(prices.tiers(), Vec::new());
    assert!(ledger.fits(&prices.tiers(), &Vec::new()));
    let tiered = ModelPrice {
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 200_000,
            price: base,
        })),
        ..ModelPrice::default()
    };
    prices.set_price_settings(BTreeMap::from([(QWEN.to_string(), tiered.into())]).into());
    assert_eq!(prices.tiers().get(QWEN), Some(&200_000));
    assert!(
        !ledger.fits(&prices.tiers(), &Vec::new()),
        "a day summarised before the tier exists must be rebuilt"
    );
}

#[test]
fn tiers_lists_the_built_in_long_context_thresholds() {
    let prices = PriceTable::embedded();
    assert_eq!(
        prices.tiers(),
        BTreeMap::from([
            (HAIKU.to_string(), 100_000),
            ("gpt-6.1-sol".to_string(), 272_000),
            ("gpt-6.2-sol".to_string(), 272_000),
        ])
    );
    assert!(prices.long_context(HAIKU, &usage(120_000, 0)));
    assert!(!prices.long_context(HAIKU, &usage(100_000, 0)));
    assert!(!prices.long_context(OPUS, &usage(10_000_000, 0)));
}
