use magic_island_settings::{
    CountedMachines, MACHINES_IN_ISLAND, MACHINES_IN_ROWS, MACHINES_IN_TOTALS,
};
use magic_island_ui_app::settings_window::MachinesControl;

use super::super::BridgeControl;
use super::*;

fn count_only_own(desk: &Desk) {
    let choices = desk.switches.choices();
    for stored in [&MACHINES_IN_ISLAND, &MACHINES_IN_ROWS, &MACHINES_IN_TOTALS] {
        choices.set(stored, CountedMachines::Own);
    }
}

#[test]
fn a_new_choice_is_counted_from_what_is_held_without_the_data_thread() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(2, 2.0));
    count_only_own(&desk);
    MachinesControl::recount(&BridgeControl(Arc::clone(&desk.bridge)));
    assert_eq!(desk.newly_shown(), [own]);
    assert_eq!(desk.newly_sent(), []);
}

#[test]
fn the_choices_made_before_sync_starts_hold_from_the_first_state() {
    let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
    count_only_own(&desk);
    let own = running(1, 1.0);
    desk.bridge.own_changed(own.clone());
    desk.bridge.apply(&named(Some("pc")));
    desk.hub_events.state("mac", running(2, 2.0));
    assert_eq!(desk.newly_shown(), [own.clone(), own]);
}

#[test]
fn a_new_choice_does_nothing_while_sync_is_off() {
    let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
    let own = running(1, 1.0);
    desk.bridge.own_changed(own.clone());
    assert_eq!(desk.newly_shown(), [own]);
    let clock_reads = Arc::<AtomicU64>::default();
    let reads = Arc::clone(&clock_reads);
    desk.bridge.screen.lock().unwrap().clock = Box::new(move || {
        reads.fetch_add(1, Ordering::Relaxed);
        local(22, 12, 0)
    });
    count_only_own(&desk);
    desk.bridge.recount();
    assert_eq!(desk.newly_shown(), []);
    assert_eq!(desk.newly_sent(), []);
    assert_eq!(clock_reads.load(Ordering::Relaxed), 0);
}

#[test]
fn a_gone_machine_carries_the_moment_of_the_wall_clock() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(1, 2.0));
    *desk.local_time.lock().unwrap() = local(22, 13, 30);
    desk.hub_events.left("mac");
    let shown = desk.newly_shown().pop().unwrap();
    let gone_at: Vec<_> = shown.machines.iter().map(|seen| seen.gone_at).collect();
    assert_eq!(gone_at, [None, Some(local(22, 13, 30))]);
}
