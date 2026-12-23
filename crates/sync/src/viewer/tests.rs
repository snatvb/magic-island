use std::time::{Duration, Instant};

use chrono::NaiveDate;

use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, IslandSnapshot, SessionRow};
use magic_island_settings::CountedMachines;

use super::{Moment, Viewer};
use crate::fixtures::{NOW_MILLIS, at, full_snapshot, idle_snapshot, merged};

mod gone;
mod limits;
mod machines;

struct Clock {
    start: Instant,
}

impl Clock {
    fn new() -> Clock {
        Clock {
            start: Instant::now(),
        }
    }

    fn at(&self, millis: u64) -> Moment {
        self.on_day(22, millis)
    }

    fn tomorrow(&self, millis: u64) -> Moment {
        self.on_day(23, millis)
    }

    fn on_day(&self, day: u32, millis: u64) -> Moment {
        Moment {
            instant: self.start + Duration::from_millis(millis),
            utc: at(NOW_MILLIS + millis as i64),
            today: NaiveDate::from_ymd_opt(2026, 12, day).unwrap(),
        }
    }
}

fn idle(today_usd: f64) -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Idle {
            usd: Some(today_usd),
        },
        today_usd,
        ..idle_snapshot()
    }
}

fn running(count: usize, today_usd: f64) -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: today_usd,
            count,
        },
        today_usd,
        ..idle_snapshot()
    }
}

fn viewer_with(own: &IslandSnapshot, peers: &[(&str, &IslandSnapshot)], now: Moment) -> Viewer {
    let mut viewer = Viewer::default();
    for (name, peer) in peers {
        assert_eq!(viewer.peer_changed(name, (*peer).clone(), now), None);
    }
    assert_eq!(
        viewer.own_changed(own.clone(), now),
        merged(own, peers.iter().copied())
    );
    viewer
}

fn both(own: &IslandSnapshot, peer: &IslandSnapshot) -> Option<IslandSnapshot> {
    Some(merged(own, [("mac", peer)]))
}

fn left_at(shown: Option<IslandSnapshot>, moment: Moment) -> Option<IslandSnapshot> {
    let mut shown = shown?;
    let mac = shown.machines.iter_mut().find(|seen| seen.name == "mac")?;
    mac.gone_at = Some(moment.utc);
    Some(shown)
}

#[test]
fn without_peers_the_own_snapshot_is_shown_unchanged() {
    let clock = Clock::new();
    let mut viewer = Viewer::default();
    for own in [full_snapshot(), idle(1.0)] {
        assert_eq!(viewer.own_changed(own.clone(), clock.at(0)), own);
    }
}

#[test]
fn nothing_is_shown_before_the_first_own_snapshot() {
    let clock = Clock::new();
    let mut viewer = Viewer::default();
    assert_eq!(
        viewer.peer_changed("mac", running(1, 2.0), clock.at(0)),
        None
    );
    assert_eq!(
        viewer.peer_changed("mac", running(1, 3.0), clock.at(1)),
        None
    );
    assert_eq!(viewer.tick(clock.at(60_000)), None);
    assert_eq!(viewer.panel_opened(true, clock.at(60_000)), None);
    let own = idle(1.0);
    assert_eq!(
        Some(viewer.own_changed(own.clone(), clock.at(60_000))),
        both(&own, &running(1, 3.0))
    );
}

#[test]
fn a_dollar_change_waits_for_the_interval_since_the_last_draw() {
    for (panel_open, too_early, due) in [(false, 4_999, 5_000), (true, 999, 1_000)] {
        let clock = Clock::new();
        let own = running(1, 1.0);
        let mut viewer = viewer_with(&own, &[("mac", &running(1, 2.0))], clock.at(0));
        assert_eq!(viewer.panel_opened(panel_open, clock.at(0)), None);
        for (first_draw, usd) in [(0, 3.0), (due, 4.0)] {
            let changed = running(1, usd);
            assert_eq!(
                viewer.peer_changed("mac", changed.clone(), clock.at(first_draw + 900)),
                None
            );
            assert_eq!(viewer.tick(clock.at(first_draw + too_early)), None);
            assert_eq!(
                viewer.tick(clock.at(first_draw + due)),
                both(&own, &changed)
            );
            assert_eq!(viewer.tick(clock.at(first_draw + due)), None);
        }
    }
}

#[test]
fn a_closed_panel_returns_to_the_long_interval() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[("mac", &idle(2.0))], clock.at(0));
    viewer.panel_opened(true, clock.at(0));
    viewer.peer_changed("mac", idle(3.0), clock.at(1));
    assert_eq!(viewer.panel_opened(false, clock.at(2)), None);
    assert_eq!(viewer.tick(clock.at(4_999)), None);
    assert_eq!(viewer.tick(clock.at(5_000)), both(&own, &idle(3.0)));
}

#[test]
fn the_newest_of_two_waiting_changes_is_shown_once() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[("mac", &idle(2.0))], clock.at(0));
    viewer.peer_changed("mac", idle(3.0), clock.at(1));
    viewer.peer_changed("mac", idle(4.0), clock.at(2));
    assert_eq!(viewer.tick(clock.at(5_000)), both(&own, &idle(4.0)));
    assert_eq!(viewer.tick(clock.at(10_000)), None);
}

#[test]
fn an_own_change_shows_what_was_waiting() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    viewer.peer_changed("mac", idle(3.0), clock.at(1));
    assert_eq!(
        Some(viewer.own_changed(idle(1.5), clock.at(2))),
        both(&idle(1.5), &idle(3.0))
    );
    assert_eq!(viewer.tick(clock.at(60_000)), None);
}

#[test]
fn an_opened_panel_shows_only_what_was_waiting() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[("mac", &idle(2.0))], clock.at(0));
    assert_eq!(viewer.panel_opened(true, clock.at(1)), None);
    assert_eq!(viewer.panel_opened(false, clock.at(2)), None);
    viewer.peer_changed("mac", idle(3.0), clock.at(3));
    assert_eq!(
        viewer.panel_opened(true, clock.at(4)),
        both(&own, &idle(3.0))
    );
    assert_eq!(viewer.tick(clock.at(60_000)), None);
}

#[test]
fn a_changed_agent_count_or_period_is_shown_at_once() {
    let week = IslandSnapshot {
        period: Period::Days7,
        ..idle(2.0)
    };
    for (before, after) in [
        (running(1, 2.0), running(2, 2.0)),
        (running(2, 2.0), running(1, 2.0)),
        (running(1, 2.0), idle(2.0)),
        (idle(2.0), running(1, 2.0)),
        (idle(2.0), week),
    ] {
        let clock = Clock::new();
        let own = idle(1.0);
        let mut viewer = viewer_with(&own, &[("mac", &before)], clock.at(0));
        assert_eq!(
            viewer.peer_changed("mac", after.clone(), clock.at(1)),
            both(&own, &after)
        );
        assert_eq!(viewer.tick(clock.at(60_000)), None);
    }
}

#[test]
fn the_first_state_of_a_peer_is_shown_at_once() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[], clock.at(0));
    assert_eq!(
        viewer.peer_changed("mac", idle(2.0), clock.at(1)),
        both(&own, &idle(2.0))
    );
}

#[test]
fn an_equal_state_neither_draws_nor_waits() {
    let clock = Clock::new();
    let peer = running(1, 2.0);
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &peer)], clock.at(0));
    assert_eq!(viewer.peer_changed("mac", peer, clock.at(1)), None);
    assert_eq!(viewer.panel_opened(true, clock.at(2)), None);
    assert_eq!(viewer.tick(clock.at(60_000)), None);
}

#[test]
fn a_peer_that_left_shows_its_work_finished() {
    let clock = Clock::new();
    let own = idle(1.0);
    let peer = IslandSnapshot {
        period: Period::Today,
        ..full_snapshot()
    };
    assert!(peer.rows[0].running_since.is_some() && peer.rows[0].tokens_per_second.is_some());
    let mut busy_child = peer.clone();
    busy_child.rows[0].children[0].running_since = Some(at(NOW_MILLIS));
    busy_child.rows[0].children[0].tokens_per_second = Some(5.0);
    let mut viewer = viewer_with(&own, &[("mac", &busy_child)], clock.at(0));

    let mut finished = peer;
    finished.rows[0].running_since = None;
    finished.rows[0].tokens_per_second = None;
    finished.collapsed = Collapsed::Idle {
        usd: Some(finished.today_usd),
    };
    finished.live_tokens_per_second = None;
    finished.combined = None;
    let shown = viewer.peer_left("mac", clock.at(1));
    assert_eq!(shown, left_at(both(&own, &finished), clock.at(1)));
    assert_eq!(shown.unwrap().collapsed, Collapsed::Idle { usd: Some(2.5) });
    assert_eq!(viewer.peer_left("mac", clock.at(2)), None);
}

#[test]
fn the_idle_dollars_of_a_peer_that_left_follow_the_period() {
    let row = |id: &str, cost_usd| SessionRow {
        cost_usd,
        ..SessionRow::new(Provider::Claude, id)
    };
    for (period, month_usd, own_usd, pill) in [
        (Period::Today, Some(30.0), 0.5, Some(2.5)),
        (Period::Days7, Some(30.0), 0.5, Some(7.5)),
        (Period::Days30, Some(30.0), 0.5, Some(30.5)),
        (Period::Days30, None, 0.5, Some(0.5)),
        (Period::Hours24, Some(30.0), 0.5, Some(2.5)),
    ] {
        let clock = Clock::new();
        let peer = IslandSnapshot {
            period,
            week_usd: 7.0,
            month_usd,
            rows: vec![row("first", 4.0), row("second", 8.0)],
            ..running(1, 2.0)
        };
        let own = IslandSnapshot {
            period,
            ..idle(own_usd)
        };
        let mut viewer = viewer_with(&own, &[("mac", &peer)], clock.at(0));
        let shown = viewer.peer_left("mac", clock.at(1)).unwrap();
        assert_eq!(shown.collapsed, Collapsed::Idle { usd: pill }, "{period:?}");
    }
}

#[test]
fn an_idle_peer_leaves_unseen_and_its_dollars_stay() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    viewer.counted.rows = CountedMachines::Own;
    assert_eq!(viewer.peer_left("mac", clock.at(1)), None);
    assert_eq!(viewer.tick(clock.at(60_000)), None);
    assert_eq!(
        viewer.own_changed(idle(1.5), clock.at(60_000)).today_usd,
        3.5
    );
}

#[test]
fn an_idle_peer_that_shows_a_speed_loses_it_when_it_leaves() {
    let clock = Clock::new();
    let own = idle(1.0);
    let peer = IslandSnapshot {
        combined: Some(9.0),
        ..idle(2.0)
    };
    let mut viewer = viewer_with(&own, &[("mac", &peer)], clock.at(0));
    assert_eq!(
        viewer.peer_left("mac", clock.at(1)),
        left_at(both(&own, &idle(2.0)), clock.at(1))
    );
}

#[test]
fn a_new_day_forgets_the_peer_that_left() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[("mac", &running(1, 2.0))], clock.at(0));
    assert!(viewer.peer_left("mac", clock.at(1)).is_some());
    assert_eq!(viewer.tick(clock.at(2)), None);
    assert_eq!(viewer.tick(clock.tomorrow(3)), Some(own));
    assert_eq!(viewer.tick(clock.tomorrow(60_000)), None);
}

#[test]
fn a_new_day_keeps_the_connected_peer() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    assert_eq!(viewer.tick(clock.tomorrow(60_000)), None);
    assert_eq!(
        viewer
            .own_changed(idle(1.0), clock.tomorrow(60_000))
            .today_usd,
        3.0
    );
}

#[test]
fn every_call_of_a_new_day_forgets_the_peer_that_left() {
    type Call = fn(&mut Viewer, Moment) -> Option<IslandSnapshot>;
    let own = idle(1.0);
    let without_mac = Some(merged(&own, [("server", &idle(4.0))]));
    let calls: [(Call, Option<IslandSnapshot>); 5] = [
        (
            |viewer, now| Some(viewer.own_changed(idle(1.0), now)),
            without_mac.clone(),
        ),
        (
            |viewer, now| viewer.panel_opened(true, now),
            without_mac.clone(),
        ),
        (|viewer, now| viewer.panel_opened(false, now), None),
        (|viewer, now| viewer.peer_left("nobody", now), None),
        (
            |viewer, now| viewer.peer_changed("server", idle(4.0), now),
            None,
        ),
    ];
    for (call, expected) in calls {
        let clock = Clock::new();
        let mut viewer = viewer_with(
            &own,
            &[("mac", &idle(2.0)), ("server", &idle(4.0))],
            clock.at(0),
        );
        viewer.peer_left("mac", clock.at(1));
        assert_eq!(call(&mut viewer, clock.tomorrow(2)), expected);
        let still_due = expected.is_none().then(|| without_mac.clone()).flatten();
        assert_eq!(viewer.tick(clock.at(3)), still_due);
    }
}

#[test]
fn forgetting_a_peer_that_added_nothing_draws_nothing() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(0.0))], clock.at(0));
    viewer.counted.rows = CountedMachines::Own;
    viewer.peer_left("mac", clock.at(1));
    assert_eq!(viewer.tick(clock.tomorrow(60_000)), None);
}

#[test]
fn a_peer_that_came_back_is_shown_at_once_and_counted_once() {
    for returned in [idle(2.0), idle(3.0)] {
        let clock = Clock::new();
        let own = idle(1.0);
        let mut viewer = viewer_with(&own, &[("mac", &idle(2.0))], clock.at(0));
        viewer.peer_left("mac", clock.at(1));
        assert_eq!(
            viewer.peer_changed("mac", returned.clone(), clock.at(2)),
            both(&own, &returned)
        );
        assert_eq!(viewer.tick(clock.tomorrow(60_000)), None);
        assert_eq!(
            viewer.peer_changed("mac", idle(4.0), clock.tomorrow(60_001)),
            None
        );
    }
}

#[test]
fn a_waiting_change_outlives_the_leaving_of_its_idle_peer() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[("mac", &idle(2.0))], clock.at(0));
    viewer.counted.rows = CountedMachines::Own;
    viewer.peer_changed("mac", idle(3.0), clock.at(1));
    assert_eq!(viewer.peer_left("mac", clock.at(2)), None);
    let shown = viewer.tick(clock.at(5_000)).unwrap();
    assert_eq!(shown.today_usd, 4.0);
}

#[test]
fn a_peer_that_left_does_not_touch_the_other_one() {
    let clock = Clock::new();
    let own = idle(1.0);
    let server = running(3, 4.0);
    let mut viewer = viewer_with(
        &own,
        &[("mac", &running(1, 2.0)), ("server", &server)],
        clock.at(0),
    );
    assert_eq!(
        viewer.peer_left("mac", clock.at(1)),
        left_at(
            Some(merged(&own, [("mac", &idle(2.0)), ("server", &server)])),
            clock.at(1)
        )
    );
}

#[test]
fn an_unknown_peer_leaves_unseen() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[], clock.at(0));
    assert_eq!(viewer.peer_left("nobody", clock.at(1)), None);
    assert_eq!(viewer.tick(clock.at(60_000)), None);
}
