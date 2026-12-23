use super::*;
use crate::ModelPrice;

fn settings(prices: &[(&str, f64)], groups: &[(&str, &str)]) -> PriceSettings {
    let price = |input: f64| ModelPrice {
        input,
        ..ModelPrice::default()
    };
    PriceSettings {
        prices: prices
            .iter()
            .map(|(model, input)| (model.to_string(), price(*input).into()))
            .collect(),
        groups: groups
            .iter()
            .map(|(name, member)| (name.to_string(), vec![member.to_string()]))
            .collect(),
    }
}

#[test]
fn every_changed_missing_and_extra_price_or_group_is_one_difference() {
    let own = settings(&[("a", 1.0), ("b", 1.0)], &[("g", "x")]);
    for (other, differences) in [
        (own.clone(), 0),
        (settings(&[("a", 2.0), ("b", 1.0)], &[("g", "x")]), 1),
        (settings(&[("a", 1.0)], &[("g", "x")]), 1),
        (settings(&[("a", 1.0), ("b", 1.0), ("c", 1.0)], &[]), 2),
        (settings(&[("b", 3.0)], &[("g", "y"), ("h", "x")]), 4),
        (PriceSettings::default(), 3),
    ] {
        assert_eq!(own.count_differences(&other), differences, "{other:?}");
        assert_eq!(other.count_differences(&own), differences, "{other:?}");
    }
}
