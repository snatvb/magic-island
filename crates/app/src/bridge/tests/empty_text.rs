use super::*;

#[test]
fn an_empty_list_names_the_chosen_period() {
    let now = DateTime::from_timestamp(0, 0).expect("the epoch is a valid instant");
    for (period, text) in [
        (Period::Today, "No sessions today"),
        (Period::Hours24, "No sessions in the last 24 hours"),
        (Period::Days7, "No sessions in the last 7 days"),
        (Period::Days30, "No sessions in the last 30 days"),
    ] {
        let snapshot = IslandSnapshot {
            period,
            ..snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default())
        };
        let view = expanded_view(&snapshot, now, ShareRings::Off, SharePeriod::Week, false);
        assert_eq!(view.empty_text, text, "{period:?}");
    }
}
