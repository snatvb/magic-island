use super::*;

use magic_island_domain::period::Period;
use magic_island_protocol::ViewSettings;
use magic_island_settings::{AgentSwitches, PERIOD, SpeedWindow};

mod harness;
mod limits;
mod same_view;
mod shared_names;
mod speed;
mod usage;
mod wanted;

use harness::*;

#[test]
fn the_own_view_is_told_once_when_peers_are_wanted() {
    let own = ViewSettings {
        speed_shown: true,
        ..on_period(Period::Days7)
    };
    let served = Served::start(finished_logs("peers-start"), &own, Sync::On);

    assert_eq!(trace(&served.hear()), ["own"]);
    let heard = served.batch([DataEvent::PeersWanted(true)]);

    assert_eq!(trace(&heard), ["own view"]);
    assert!(matches!(&heard[0], Heard::OwnView(view) if *view == own));
    served.stop();
}

#[test]
fn a_joining_peer_gets_one_snapshot_counted_with_its_view() {
    let served = Served::started(finished_logs("peers-join"), &on_period(Period::Today));

    let heard = served.batch([joins("mac", &on_period(Period::Days7))]);

    assert_eq!(trace(&heard), ["mac"]);
    let snapshot = state_of(&heard, "mac");
    assert_eq!(snapshot.period, Period::Days7);
    assert!(snapshot.rows.iter().any(|row| row.id == "old"));
    served.stop();
}

#[test]
fn two_peers_with_different_periods_each_get_their_own_snapshot_of_a_new_answer() {
    let served = Served::started(finished_logs("peers-two"), &on_period(Period::Today));
    served.batch([
        joins("mac", &on_period(Period::Days7)),
        joins("pc", &on_period(Period::Today)),
    ]);

    let heard = served.batch([served.append_claude_answer("msg_new")]);

    assert_eq!(trace(&heard), ["own", "mac", "pc"]);
    let rows = |peer: &str| state_of(&heard, peer).rows.len();
    assert_eq!((rows("mac"), rows("pc")), (2, 1));
    served.stop();
}

#[test]
fn a_change_the_peer_hides_reaches_only_the_own_snapshot() {
    let mut agents = AgentSwitches::default();
    agents.toggle_sessions(Provider::Codex.key());
    let without_codex = ViewSettings {
        agents,
        ..ViewSettings::default()
    };
    let served = Served::started(finished_logs("peers-hidden"), &ViewSettings::default());
    served.batch([joins("mac", &without_codex)]);

    let heard = served.batch([served.append_codex_answer()]);

    assert_eq!(trace(&heard), ["own"]);
    served.stop();
}

#[test]
fn every_view_a_peer_sends_is_answered_even_an_equal_one() {
    let served = Served::started(finished_logs("peers-again"), &ViewSettings::default());
    for period in [Period::Days7, Period::Days7, Period::Hours24] {
        let heard = served.batch([joins("mac", &on_period(period))]);

        assert_eq!(trace(&heard), ["mac"]);
        assert_eq!(state_of(&heard, "mac").period, period);
    }
    served.stop();
}

#[test]
fn a_peer_that_left_gets_nothing() {
    let served = Served::started(finished_logs("peers-left"), &ViewSettings::default());
    let view = ViewSettings::default();
    served.batch([joins("mac", &view)]);
    assert!(served.batch([peer_view("mac", None)]).is_empty());

    let heard = served.batch([served.append_claude_answer("msg_new")]);

    assert_eq!(trace(&heard), ["own"]);
    served.stop();
}

#[test]
fn the_last_request_of_a_peer_in_a_batch_wins() {
    let served = Served::started(finished_logs("peers-last"), &ViewSettings::default());
    let view = ViewSettings::default();

    let joined_and_left = served.batch([joins("mac", &view), peer_view("mac", None)]);
    let left_and_joined = served.batch([peer_view("mac", None), joins("mac", &view)]);

    assert!(joined_and_left.is_empty(), "{joined_and_left:?}");
    assert_eq!(trace(&left_and_joined), ["mac"]);
    served.stop();
}

#[test]
fn a_view_change_tells_the_own_view_once_and_only_when_it_differs() {
    let served = Served::started(finished_logs("peers-view"), &on_period(Period::Today));

    let unchanged = served.batch([DataEvent::ViewChanged]);
    served.own.choices().set(&PERIOD, Period::Days7);
    let changed = served.batch([DataEvent::ViewChanged]);
    let repeated = served.batch([DataEvent::ViewChanged]);

    assert!(unchanged.is_empty(), "{unchanged:?}");
    assert_eq!(trace(&changed), ["own", "own view"]);
    assert!(matches!(&changed[1], Heard::OwnView(view) if view.period == Period::Days7));
    assert!(repeated.is_empty(), "{repeated:?}");
    served.stop();
}

#[test]
fn a_price_for_a_model_nobody_used_here_changes_only_the_own_view() {
    let served = Served::started(finished_logs("peers-prices"), &ViewSettings::default());
    let prices = PriceSettings::from(qwen_price(1.0));

    let heard = served.batch([DataEvent::Prices(prices.clone())]);

    assert_eq!(trace(&heard), ["own view"]);
    assert!(matches!(&heard[0], Heard::OwnView(view) if view.prices == prices));
    served.stop();
}

#[test]
fn an_idle_rebuild_of_the_own_snapshot_rebuilds_the_peers_too() {
    let view = with_speed(false, SpeedWindow::S5);
    let served = Served::started(running_logs("peers-idle"), &view);
    let joined = served.batch([joins("mac", &view)]);
    assert!(state_of(&joined, "mac").rows[0].running_since.is_some());

    served.move_clock("2026-12-04T12:20:00Z");
    let heard = served.pass(IDLE);

    assert_eq!(trace(&heard), ["own", "mac"]);
    assert_eq!(state_of(&heard, "mac").rows[0].running_since, None);
    served.stop();
}

#[test]
fn a_quiet_machine_repeats_its_state_once_on_every_new_day() {
    let served = Served::started(finished_logs("peers-days"), &on_period(Period::Today));
    served.batch([joins("mac", &on_period(Period::Days7))]);

    let states_after = |instant: &str| {
        served.move_clock(instant);
        let heard = [served.pass(IDLE), served.pass(IDLE)].concat();
        trace(&heard).iter().filter(|name| *name == "mac").count()
    };

    for day in ["2026-12-05", "2026-12-06"] {
        assert_eq!(states_after(&format!("{day}T00:00:20Z")), 1, "{day}");
        assert_eq!(states_after(&format!("{day}T23:59:00Z")), 0, "{day}");
    }
    served.stop();
}

#[test]
fn without_a_peer_output_a_peer_view_counts_nothing() {
    let served = Served::start(
        running_logs("peers-off"),
        &with_speed(false, SpeedWindow::M1),
        Sync::Off,
    );
    assert_eq!(trace(&served.hear()), ["own"]);
    let clock_reads_of = |event: DataEvent| {
        let before = served.clock_reads.load(Ordering::SeqCst);
        let heard = served.batch([event]);
        assert!(heard.is_empty(), "{heard:?}");
        served.clock_reads.load(Ordering::SeqCst) - before
    };

    let plain = clock_reads_of(DataEvent::ViewChanged);
    let with_a_peer = clock_reads_of(joins("mac", &with_speed(true, SpeedWindow::S5)));

    assert_eq!(with_a_peer, plain);
    assert_eq!(served.current_wait(), IDLE);
    served.stop();
}
