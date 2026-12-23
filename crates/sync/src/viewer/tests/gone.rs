use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, IslandSnapshot, SessionRow};

use super::{Clock, idle, running, viewer_with};
use crate::fixtures::{idle_snapshot, share};
use crate::viewer::Viewer;

fn own_in(period: Period) -> IslandSnapshot {
    let (today_usd, week_usd, month_usd) = (1.0, 10.0, 100.0);
    IslandSnapshot {
        period,
        collapsed: Collapsed::Idle {
            usd: Some(match period {
                Period::Today | Period::Hours24 => today_usd,
                Period::Days7 => week_usd,
                Period::Days30 => month_usd,
            }),
        },
        today_usd,
        week_usd,
        month_usd: Some(month_usd),
        ..idle_snapshot()
    }
}

fn peer_in(period: Period, month_usd: Option<f64>) -> IslandSnapshot {
    IslandSnapshot {
        period,
        week_usd: 20.0,
        month_usd,
        rows: vec![SessionRow {
            cost_usd: 0.5,
            ..SessionRow::new(Provider::Claude, "session")
        }],
        ..running(1, 2.0)
    }
}

fn row_ids(snapshot: &IslandSnapshot) -> Vec<&str> {
    snapshot.rows.iter().map(|row| row.id.as_str()).collect()
}

fn pill(usd: f64) -> Collapsed {
    Collapsed::Idle { usd: Some(usd) }
}

#[test]
fn a_loss_noticed_on_another_day_forgets_the_peer_at_once() {
    for ticks_before_the_loss in [0, 3] {
        for peer in [idle(50.0), running(1, 50.0)] {
            let clock = Clock::new();
            let own = idle(1.0);
            let mut viewer = viewer_with(&own, &[("pc", &peer)], clock.at(0));
            for tick in 0..ticks_before_the_loss {
                assert_eq!(viewer.tick(clock.tomorrow(36_000_000 + tick)), None);
            }
            assert_eq!(
                viewer.peer_left("pc", clock.tomorrow(36_000_010)),
                Some(own.clone())
            );
            assert_eq!(viewer.tick(clock.tomorrow(36_100_000)), None);
            assert_eq!(viewer.own_changed(own.clone(), clock.tomorrow(0)), own);
        }
    }
}

#[test]
fn a_state_of_the_new_day_keeps_the_peer_for_that_day() {
    for state_of_today in [idle(50.0), idle(3.0)] {
        let clock = Clock::new();
        let mut viewer = viewer_with(&idle(1.0), &[("pc", &idle(50.0))], clock.at(0));
        let expected = 1.0 + state_of_today.today_usd;
        viewer.peer_changed("pc", state_of_today, clock.tomorrow(1));
        viewer.peer_left("pc", clock.tomorrow(2));
        let shown = viewer.own_changed(idle(1.0), clock.tomorrow(3));
        assert_eq!(shown.today_usd, expected);
    }
}

#[test]
fn the_pill_and_the_rows_of_a_gone_peer_follow_the_own_period() {
    let clock = Clock::new();
    let peer = peer_in(Period::Today, Some(200.0));
    let mut viewer = viewer_with(&own_in(Period::Today), &[("pc", &peer)], clock.at(0));
    let left = viewer.peer_left("pc", clock.at(1)).unwrap();
    assert_eq!(left.collapsed, pill(3.0));
    assert_eq!(row_ids(&left), ["pc/session"]);
    for (period, usd, rows) in [
        (Period::Days7, 30.0, vec![]),
        (Period::Hours24, 3.0, vec![]),
        (Period::Days30, 300.0, vec![]),
        (Period::Today, 3.0, vec!["pc/session"]),
    ] {
        let shown = viewer.own_changed(own_in(period), clock.at(2));
        assert_eq!(shown.collapsed, pill(usd), "{period:?}");
        assert_eq!(row_ids(&shown), rows, "{period:?}");
    }
}

#[test]
fn an_idle_peer_keeps_the_24_hours_it_counted_itself() {
    let clock = Clock::new();
    let own = own_in(Period::Hours24);
    let peer = IslandSnapshot {
        collapsed: pill(9.0),
        ..peer_in(Period::Hours24, Some(200.0))
    };
    let mut viewer = viewer_with(&own, &[("pc", &peer)], clock.at(0));
    let left = viewer.peer_left("pc", clock.at(1)).unwrap();
    assert_eq!(left.collapsed, pill(10.0));
    let day = viewer.own_changed(own, clock.at(2));
    assert_eq!(day.collapsed, pill(10.0));
    let today = viewer.own_changed(own_in(Period::Today), clock.at(3));
    assert_eq!(today.collapsed, pill(3.0));
}

#[test]
fn an_idle_sum_of_another_period_is_not_taken_for_24_hours() {
    let clock = Clock::new();
    let peer = IslandSnapshot {
        collapsed: pill(20.0),
        ..peer_in(Period::Days7, Some(200.0))
    };
    let mut viewer = viewer_with(&own_in(Period::Days7), &[("pc", &peer)], clock.at(0));
    viewer.peer_left("pc", clock.at(1));
    let day = viewer.own_changed(own_in(Period::Hours24), clock.at(2));
    assert_eq!(day.collapsed, pill(3.0));
}

#[test]
fn a_gone_peer_without_a_month_leaves_the_own_month_visible() {
    let clock = Clock::new();
    let peer = IslandSnapshot {
        month_models: vec![share("Opus", 7.0, 7)],
        month_agents: vec![share("Claude", 7.0, 7)],
        ..peer_in(Period::Days30, None)
    };
    let own = own_in(Period::Days30);
    let mut viewer = viewer_with(&own, &[("pc", &peer)], clock.at(0));
    assert_eq!(viewer.own_changed(own, clock.at(0)).month_usd, None);
    let shown = viewer.peer_left("pc", clock.at(1)).unwrap();
    assert_eq!(shown.month_usd, Some(100.0));
    assert_eq!(shown.collapsed, pill(100.0));
    assert_eq!((shown.month_models, shown.month_agents), (vec![], vec![]));
}

#[test]
fn letter_case_does_not_make_another_machine() {
    let clock = Clock::new();
    let own = own_in(Period::Today);
    let peer = peer_in(Period::Today, None);
    let mut viewer = viewer_with(&own, &[("PC", &peer)], clock.at(0));
    assert!(viewer.peer_left("pC", clock.at(1)).is_some());
    let back = viewer.peer_changed("pc", peer, clock.at(2)).unwrap();
    assert_eq!(back.today_usd, 3.0);
    assert_eq!(row_ids(&back), ["pc/session"]);
}

#[test]
fn an_equal_state_under_another_spelling_renames_the_rows() {
    let clock = Clock::new();
    let own = own_in(Period::Today);
    let peer = peer_in(Period::Today, None);
    let mut viewer: Viewer = viewer_with(&own, &[("PC", &peer)], clock.at(0));
    assert_eq!(viewer.peer_changed("pc", peer, clock.at(1)), None);
    let shown = viewer.own_changed(own, clock.at(2));
    assert_eq!(row_ids(&shown), ["pc/session"]);
}
