use magic_island_island::IslandSnapshot;
use magic_island_settings::{CountedMachines, MachineIcon};

use super::{Clock, idle, running, viewer_with};
use crate::merge::Counted;
use crate::viewer::Viewer;

fn names(snapshot: &IslandSnapshot) -> Vec<&str> {
    let machines = snapshot.machines.iter();
    machines.map(|machine| machine.name.as_str()).collect()
}

const ONLY_OWN: Counted = Counted {
    island: CountedMachines::Own,
    rows: CountedMachines::Own,
    totals: CountedMachines::Own,
};

#[test]
fn this_machine_is_seen_under_the_name_the_viewer_was_given() {
    let clock = Clock::new();
    let mut viewer = Viewer::new("work-pc", MachineIcon::Server, Counted::default());
    assert_eq!(names(&viewer.own_changed(idle(1.0), clock.at(0))), [""; 0]);
    let shown = viewer.peer_changed("mac", idle(2.0), clock.at(1)).unwrap();
    assert_eq!(names(&shown), ["work-pc", "mac"]);
}

#[test]
fn the_end_of_a_link_is_remembered_until_the_machine_is_back() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &running(1, 2.0))], clock.at(0));
    let mac_gone_at = |shown: &IslandSnapshot| shown.machines[1].gone_at;
    let left = viewer.peer_left("mac", clock.at(1)).unwrap();
    assert_eq!(mac_gone_at(&left), Some(clock.at(1).utc));
    assert_eq!(left.machines[1].running, 0);
    assert_eq!(left.machines[0].gone_at, None);

    assert_eq!(viewer.peer_left("mac", clock.at(500)), None);
    let later = viewer.own_changed(idle(1.0), clock.at(9_000));
    assert_eq!(mac_gone_at(&later), Some(clock.at(1).utc));

    let back = viewer.peer_changed("mac", idle(2.0), clock.at(10_000));
    assert_eq!(mac_gone_at(&back.unwrap()), None);
}

#[test]
fn an_idle_machine_that_left_is_shown_as_gone_at_once() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    let shown = viewer.peer_left("mac", clock.at(1)).unwrap();
    assert_eq!(shown.machines[1].gone_at, Some(clock.at(1).utc));
}

#[test]
fn the_group_of_a_gone_machine_leaves_at_midnight() {
    let clock = Clock::new();
    let peers = [("mac", &idle(0.0)), ("nas", &idle(0.0))];
    let mut viewer = viewer_with(&idle(1.0), &peers, clock.at(0));
    viewer.peer_left("mac", clock.at(1));
    let shown = viewer.tick(clock.tomorrow(2)).unwrap();
    assert_eq!(names(&shown), ["", "nas"]);
}

#[test]
fn names_that_differ_only_in_case_are_one_machine() {
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("Mac", &idle(2.0))], clock.at(0));
    let shown = viewer.peer_changed("mac", running(1, 2.0), clock.at(1));
    assert_eq!(names(&shown.unwrap()), ["", "mac"]);
}

#[test]
fn another_choice_is_counted_from_what_is_held_and_shown_at_once() {
    let clock = Clock::new();
    let own = idle(1.0);
    let mut viewer = viewer_with(&own, &[("mac", &running(1, 2.0))], clock.at(0));
    let everything = viewer.own_changed(own.clone(), clock.at(1));
    assert_eq!(viewer.count(ONLY_OWN, clock.at(2)), Some(own.clone()));
    assert_eq!(viewer.own_changed(own.clone(), clock.at(3)), own);
    assert_eq!(
        viewer.count(Counted::default(), clock.at(4)),
        Some(everything)
    );
}

#[test]
fn another_choice_shows_nothing_before_the_first_own_snapshot() {
    let clock = Clock::new();
    let mut viewer = Viewer::default();
    viewer.peer_changed("mac", idle(2.0), clock.at(0));
    assert_eq!(viewer.count(ONLY_OWN, clock.at(1)), None);
}

fn icons(snapshot: &IslandSnapshot) -> Vec<MachineIcon> {
    let machines = snapshot.machines.iter();
    machines.map(|machine| machine.icon).collect()
}

#[test]
fn every_machine_is_seen_with_its_icon_also_after_it_left() {
    use MachineIcon::{Desktop, Laptop, Server};
    let clock = Clock::new();
    let mut viewer = Viewer::new("work-pc", Server, Counted::default());
    viewer.own_changed(idle(1.0), clock.at(0));
    assert_eq!(viewer.peer_joined("Mac", Laptop, clock.at(1)), None);
    viewer.peer_changed("mac", idle(2.0), clock.at(2));
    let shown = viewer.peer_changed("nas", idle(3.0), clock.at(3)).unwrap();
    assert_eq!(icons(&shown), [Server, Laptop, Desktop]);
    let left = viewer.peer_left("mac", clock.at(4)).unwrap();
    assert_eq!(icons(&left), [Server, Laptop, Desktop]);
}

#[test]
fn another_icon_is_shown_at_once_and_the_same_one_is_not_drawn_again() {
    use MachineIcon::{Cloud, Desktop};
    let clock = Clock::new();
    let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(2.0))], clock.at(0));
    let shown = viewer.peer_joined("mac", Cloud, clock.at(1)).unwrap();
    assert_eq!(icons(&shown), [Desktop, Cloud]);
    assert_eq!(viewer.peer_joined("mac", Cloud, clock.at(2)), None);
}

#[test]
fn a_renamed_machine_is_counted_once_also_when_its_old_link_ends_later() {
    for old_link_ends_first in [true, false] {
        let clock = Clock::new();
        let mut viewer = viewer_with(&idle(1.0), &[("mac", &idle(10.0))], clock.at(0));
        if old_link_ends_first {
            viewer.peer_left("mac", clock.at(1));
            let shown = viewer.peer_renamed("Mac", clock.at(2)).unwrap();
            assert_eq!(names(&shown), [""; 0]);
        } else {
            assert_eq!(viewer.peer_renamed("Mac", clock.at(1)), None);
            viewer.peer_left("mac", clock.at(2));
        }
        let shown = viewer.peer_changed("macbook", idle(10.0), clock.at(3));
        let shown = shown.unwrap();
        assert_eq!(names(&shown), ["", "macbook"]);
        assert_eq!(shown.today_usd, 11.0);
        assert_eq!(viewer.peer_renamed("mac", clock.at(4)), None);
    }
}
