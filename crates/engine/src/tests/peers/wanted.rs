use super::*;

use std::sync::atomic::AtomicUsize;

use crate::peers::Peers;

const WANTED: DataEvent = DataEvent::PeersWanted(true);
const NOT_WANTED: DataEvent = DataEvent::PeersWanted(false);

fn change_the_own_view(served: &Served) -> DataEvent {
    served.own.choices().set(&PERIOD, Period::Days7);
    DataEvent::ViewChanged
}

fn assert_only_the_own_snapshot_is_told(served: &Served) {
    let view = on_period(Period::Days30);
    let joined = served.batch([joins("mac", &view)]);
    let answered = served.batch([served.append_claude_answer("msg_new")]);
    let view_changed = served.batch([change_the_own_view(served)]);
    assert!(joined.is_empty(), "{joined:?}");
    assert_eq!(trace(&answered), ["own"]);
    assert_eq!(trace(&view_changed), ["own"]);
}

#[test]
fn nothing_is_told_to_peers_before_they_are_wanted() {
    let served = Served::start(
        finished_logs("peers-before"),
        &on_period(Period::Today),
        Sync::On,
    );
    assert_eq!(trace(&served.hear()), ["own"]);
    assert_only_the_own_snapshot_is_told(&served);
    served.stop();
}

#[test]
fn peers_that_are_no_longer_wanted_are_forgotten_and_ignored() {
    let today = on_period(Period::Today);
    let served = Served::started(finished_logs("peers-unwanted"), &today);
    served.batch([joins("pc", &today)]);

    let heard = served.batch([NOT_WANTED]);

    assert!(heard.is_empty(), "{heard:?}");
    assert_only_the_own_snapshot_is_told(&served);
    served.stop();
}

#[test]
fn wanting_peers_again_forgets_them_and_repeats_the_unchanged_own_view() {
    let today = on_period(Period::Today);
    let served = Served::started(finished_logs("peers-rewanted"), &today);
    served.batch([joins("mac", &today)]);

    for events in [vec![WANTED], vec![NOT_WANTED, WANTED]] {
        let heard = served.batch(events);
        assert_eq!(trace(&heard), ["own view"]);
    }
    let answered = served.batch([served.append_claude_answer("msg_new")]);

    assert_eq!(trace(&answered), ["own"]);
    served.stop();
}

#[test]
fn only_views_that_come_after_the_wish_count_within_a_batch() {
    let today = on_period(Period::Today);
    for restarts in [false, true] {
        let served = Served::start(finished_logs("peers-order"), &today, Sync::On);
        if restarts {
            served.batch([WANTED]);
        }
        served.hear();

        let heard = served.batch([joins("mac", &today), WANTED, joins("pc", &today)]);

        assert_eq!(trace(&heard), ["own view", "pc"], "{restarts}");
        served.stop();
    }
}

#[test]
fn an_unwanted_output_costs_as_much_as_none() {
    let reads_with = |sync: Sync| {
        let view = with_speed(true, SpeedWindow::S5);
        let served = Served::start(running_logs("peers-cost"), &view, sync);
        let before = served.clock_reads.load(Ordering::SeqCst);
        served.batch([joins("mac", &with_speed(true, SpeedWindow::S15))]);
        served.pass(HALF_OF_FIVE_SECONDS);
        served.batch([DataEvent::ViewChanged]);
        let reads = served.clock_reads.load(Ordering::SeqCst) - before;
        served.stop();
        reads
    };
    assert_eq!(reads_with(Sync::On), reads_with(Sync::Off));
}

#[test]
fn a_quiet_turn_without_watchers_does_not_look_at_the_data() {
    let root = running_logs("peers-quiet");
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);
    let clock: Clock = Box::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        utc(NOON)
    });
    let source = scanned_source(&root, SpeedWindowSwitches::default(), clock);
    let (output, heard) = heard_output();
    let mut peers = Peers::new(Some(output));
    let mut reads_of_a_turn = || {
        let before = reads.load(Ordering::SeqCst);
        peers.refresh_ticking(&source, Instant::now());
        reads.load(Ordering::SeqCst) - before
    };

    assert_eq!(reads_of_a_turn(), 0);
    assert!(heard.try_iter().next().is_none());
}
