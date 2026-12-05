use crate::island::fixtures::{OPUS, finished, snapshot_in, utc, within};
use crate::island::*;
use crate::period::Period;

fn idle_usd(snapshot: &IslandSnapshot) -> Option<f64> {
    match snapshot.collapsed {
        Collapsed::Idle { usd } => usd,
        ref other => panic!("expected an idle collapse, got {other:?}"),
    }
}

#[test]
fn the_idle_pill_sums_the_chosen_period() {
    let sessions = [
        finished("today", OPUS, utc("2026-12-02T10:00:00Z"), 1),
        finished("yesterday", OPUS, utc("2026-12-01T14:00:00Z"), 2),
        finished("last_week", OPUS, utc("2026-11-27T12:00:00Z"), 4),
    ];
    for (period, expected) in [
        (Period::Today, Some(1.0)),
        (Period::Hours24, Some(3.0)),
        (Period::Days7, Some(7.0)),
        (Period::Days30, None),
    ] {
        let usd = idle_usd(&snapshot_in(&sessions, "2026-12-02T12:00:00Z", period));
        assert_eq!(usd.is_some(), expected.is_some(), "{period:?}");
        if let (Some(usd), Some(expected)) = (usd, expected) {
            assert!(within(usd, expected), "{period:?}: {usd:?}");
        }
    }
}

#[test]
fn the_thirty_day_idle_pill_takes_the_month_total_once_it_is_known() {
    let sessions = [finished("today", OPUS, utc("2026-12-02T10:00:00Z"), 1)];
    let mut thirty = snapshot_in(&sessions, "2026-12-02T12:00:00Z", Period::Days30);
    assert_eq!(idle_usd(&thirty), None);
    thirty.month_usd = Some(9.0);
    thirty.apply_month_pill();
    assert_eq!(idle_usd(&thirty), Some(9.0));

    let mut today = snapshot_in(&sessions, "2026-12-02T12:00:00Z", Period::Today);
    today.month_usd = Some(9.0);
    today.apply_month_pill();
    assert_eq!(idle_usd(&today), Some(1.0));
}
