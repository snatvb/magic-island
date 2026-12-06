mod limits;
mod periods;
mod random;
mod shares;
mod thirty_days;
mod totals;

use crate::island::fixtures::{OPUS, finished, running, snapshot, utc, within};
use crate::island::*;

#[test]
fn nothing_at_all_gives_an_empty_idle_snapshot() {
    let snapshot = snapshot(&[], &[], "2026-11-30T12:00:00Z", 0);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(0.0) });
    assert!(snapshot.rows.is_empty());
    assert!(snapshot.limit_groups.is_empty());
    assert_eq!(snapshot.rings, LimitRings::default());
    assert!(within(snapshot.today_usd, 0.0));
    assert!(within(snapshot.week_usd, 0.0));
    assert!(snapshot.unpriced_models.is_empty());
    assert!(snapshot.models_seen.is_empty());
}

#[test]
fn running_sessions_collapse_into_providers_dollars_and_count() {
    let first = running("run_a", OPUS, utc("2026-12-02T11:58:00Z"), 4);
    let second = running("run_b", OPUS, utc("2026-12-02T11:57:00Z"), 8);
    let done = finished("done_c", OPUS, utc("2026-12-02T11:50:00Z"), 1);
    let snapshot = snapshot(&[first, second, done], &[], "2026-12-02T12:00:00Z", 0);
    match &snapshot.collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        } => {
            assert_eq!(providers, &vec![Provider::Claude]);
            assert!(within(*total_usd, 12.0), "{total_usd:?}");
            assert_eq!(*count, 2);
        }
        other => panic!("expected a running collapse, got {other:?}"),
    }
    assert_eq!(snapshot.rows.len(), 3);
    assert_eq!(snapshot.rows[0].name, "run_b");
    assert_eq!(snapshot.rows[0].model, "opus");
    assert_eq!(
        snapshot.rows[0].running_since,
        Some(utc("2026-12-02T11:55:00Z"))
    );
    assert!(within(snapshot.rows[0].cost_usd, 8.0));
    assert_eq!(snapshot.rows[1].name, "run_a");
    assert_eq!(
        snapshot.rows[1].running_since,
        Some(utc("2026-12-02T11:56:00Z"))
    );
    assert!(within(snapshot.rows[1].cost_usd, 4.0));
    assert_eq!(snapshot.rows[2].name, "done_c");
    assert_eq!(snapshot.rows[2].running_since, None);
    assert!(within(snapshot.rows[2].cost_usd, 1.0));
}
