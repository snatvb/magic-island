use super::*;

use magic_island_settings::{IslandSpeedMode, SpeedWindow};

const ROW_TICK: Duration = Duration::from_secs(5);

#[test]
fn a_peers_speed_ticks_at_its_interval_without_the_own_snapshot() {
    let served = Served::started(
        running_logs("peers-tick"),
        &with_speed(false, SpeedWindow::M1),
    );
    let joined = served.batch([joins("mac", &with_speed(true, SpeedWindow::S5))]);
    let speed = |heard: &[Heard]| state_of(heard, "mac").live_tokens_per_second;
    assert_eq!(speed(&joined), Some(36.0));

    for (instant, expected) in [
        ("2026-12-04T12:00:23Z", Some(24.0)),
        ("2026-12-04T12:00:24Z", Some(12.0)),
        ("2026-12-04T12:01:15Z", None),
    ] {
        served.move_clock(instant);
        let early = served.pass(HALF_OF_FIVE_SECONDS - MOMENT);
        let ticked = served.pass(MOMENT);

        assert!(early.is_empty(), "{early:?}");
        assert_eq!(trace(&ticked), ["mac"], "{instant}");
        assert_eq!(speed(&ticked), expected, "{instant}");
    }
    assert!(served.current_wait() > HALF_OF_FIVE_SECONDS);
    served.stop();
}

#[test]
fn a_peer_ticking_twice_as_often_does_not_hold_back_the_own_speed() {
    let served = Served::started(
        running_logs("peers-ticks"),
        &with_speed(true, SpeedWindow::S15),
    );
    served.batch([joins("mac", &with_speed(true, SpeedWindow::S5))]);

    served.move_clock("2026-12-04T12:00:23Z");
    let first = served.pass(HALF_OF_FIVE_SECONDS);
    served.move_clock("2026-12-04T12:00:24Z");
    let second = served.pass(HALF_OF_FIVE_SECONDS);

    assert_eq!(trace(&first), ["mac"]);
    assert_eq!(trace(&second), ["own", "mac"]);
    served.stop();
}

#[test]
fn the_loop_wakes_at_the_shorter_of_the_own_and_the_peers_interval() {
    for (own, peer) in [
        (SpeedWindow::S5, SpeedWindow::M5),
        (SpeedWindow::M5, SpeedWindow::S5),
    ] {
        let served = Served::started(running_logs("peers-shorter"), &with_speed(true, own));

        served.batch([joins("mac", &with_speed(true, peer))]);

        assert_eq!(served.current_wait(), HALF_OF_FIVE_SECONDS, "{own:?}");
        served.stop();
    }
}

#[test]
fn a_peer_ticks_only_while_its_view_shows_a_speed_it_has() {
    let island_faded = "2026-12-04T12:00:26Z";
    let row_faded = "2026-12-04T12:05:26Z";
    let cases = [
        (
            NOON,
            true,
            IslandSpeedMode::Throughput,
            HALF_OF_FIVE_SECONDS,
        ),
        (NOON, false, IslandSpeedMode::Throughput, IDLE),
        (island_faded, true, IslandSpeedMode::Throughput, ROW_TICK),
        (
            island_faded,
            true,
            IslandSpeedMode::Combined,
            HALF_OF_FIVE_SECONDS,
        ),
        (row_faded, true, IslandSpeedMode::Throughput, IDLE),
    ];
    for (instant, speed_shown, speed_mode, expected) in cases {
        let served = Served::started(running_logs("peers-mode"), &ViewSettings::default());
        served.move_clock(instant);

        served.batch([joins(
            "mac",
            &ViewSettings {
                speed_mode,
                ..with_speed(speed_shown, SpeedWindow::S5)
            },
        )]);

        assert_eq!(
            served.current_wait(),
            expected,
            "{instant} {speed_shown} {speed_mode:?}"
        );
        served.stop();
    }
}
