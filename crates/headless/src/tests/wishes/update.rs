use std::io::{BufRead, BufReader, Write};

use magic_island_update::{UpdateFailure, UpdateProgress, installing};

use super::*;
use crate::updates::tests::{Lab, downloading, failed, newer};

fn mac(network: &LocalNetwork, name: &str) -> Machine {
    let own = Hello {
        app: Some(own_version()),
        ..Hello::new(name, MachineIcon::Laptop)
    };
    let stream = network.stream_to_the_island();
    let meeting = Meeting::greet(stream, own, LINK_TIMINGS).unwrap();
    Machine::over(meeting.into_link().unwrap())
}

fn hello_of_the_server(network: &LocalNetwork, name: &str) -> Hello {
    wait_for("the greeting under this name", || {
        let mut stream = network.stream_to_the_island();
        let own = Message::Hello(Hello::new("reader", MachineIcon::Laptop));
        stream.write_all(own.to_line().unwrap().as_bytes()).ok()?;
        let mut line = String::new();
        let read = BufReader::new(stream).read_line(&mut line).ok()?;
        if read == 0 {
            return None;
        }
        match Message::from_line(&line).ok()? {
            Message::Hello(hello) => (hello.name == name).then_some(hello),
            other => panic!("not a greeting: {other:?}"),
        }
    })
}

fn next_told(machine: &Machine) -> Option<UpdateProgress> {
    machine.wait_for(|message| match message {
        Received::UpdateState(progress) => Some(progress),
        _ => None,
    })
}

#[test]
fn a_linked_machine_starts_the_update_and_hears_how_it_goes() {
    log_text();
    let lab = Lab::new();
    let mut desk = Desk::with(Some(lab.updates(Instant::now())));
    let machine = mac(&desk.network, "updating-mac");
    machine.outbox.want(MachineWish::Update(newer()));
    desk.takes(&[]);
    assert_eq!(*lab.unit.started.borrow(), [newer()]);
    assert_eq!(next_told(&machine), Some(downloading(newer())));
    assert_eq!(desk.restarts(), 1, "only the first start");
    let line = format!("update: {} (asked by updating-mac)", newer());
    assert_eq!(log_text().matches(&line).count(), 1);
}

#[test]
fn an_update_that_cannot_start_answers_every_wish_of_a_linked_machine() {
    let lab = Lab::new();
    lab.unit.refuses.set(true);
    let mut desk = Desk::with(Some(lab.updates(Instant::now())));
    let machine = mac(&desk.network, "refused-mac");
    let failure = Some(failed(newer(), UpdateFailure::Other));
    for attempt in ["the first", "the second"] {
        machine.outbox.want(MachineWish::Update(newer()));
        desk.takes(&[]);
        let mut answer = next_told(&machine);
        if answer == Some(downloading(newer())) {
            answer = next_told(&machine);
        }
        assert_eq!(answer, failure, "{attempt}");
    }
}

#[test]
fn what_the_note_says_later_is_told_without_a_wish() {
    let lab = Lab::new();
    lab.unit.lives.set(true);
    lab.note.write(downloading(newer())).unwrap();
    let long_ago = Instant::now() - Duration::from_secs(2);
    let mut desk = Desk::with(Some(lab.updates(long_ago)));
    let machine = mac(&desk.network, "mac");
    let failure = failed(newer(), UpdateFailure::Download);
    lab.note.write(failure).unwrap();
    assert!(desk.server.take_wishes_within(None), "a look, not a wish");
    assert_eq!(next_told(&machine), Some(failure));
}

#[test]
fn a_rename_an_icon_and_an_update_in_one_second_all_happen() {
    let lab = Lab::new();
    let mut desk = Desk::with(Some(lab.updates(Instant::now())));
    assert_eq!(desk.restarts(), 1);
    let later = magic_island_update::Version {
        patch: 9,
        ..newer()
    };
    desk.takes(&[
        ("mac", MachineWish::Update(newer())),
        ("mac", name("office")),
        ("pc", MachineWish::Update(later)),
        ("mac", MachineWish::Icon(MachineIcon::Cloud)),
    ]);
    assert_eq!(desk.restarts(), 1);
    assert_eq!(*lab.unit.started.borrow(), [later]);
    let stored = desk.stored();
    assert_eq!(stored.name.as_deref(), Some("office"));
    assert_eq!(stored.icon, Some(MachineIcon::Cloud));
    let hello = hello_of_the_server(&desk.network, "office");
    assert!(hello.takes_update);
    assert_eq!(hello.update, Some(downloading(later)));
}

#[test]
fn a_failure_of_a_newer_version_is_in_the_first_greeting_and_after_a_restart_of_the_links() {
    let lab = Lab::new();
    let failure = failed(newer(), UpdateFailure::DidNotStart);
    lab.note.write(failure).unwrap();
    let mut desk = Desk::with(Some(lab.updates(Instant::now())));
    assert_eq!(
        hello_of_the_server(&desk.network, "mini").update,
        Some(failure)
    );
    desk.takes(&[("mac", name("office"))]);
    let hello = hello_of_the_server(&desk.network, "office");
    assert_eq!(hello.update, Some(failure));
}

#[test]
fn an_island_without_a_window_takes_no_updates() {
    let mut desk = Desk::new();
    assert!(!hello_of_the_server(&desk.network, "mini").takes_update);
    desk.takes(&[
        ("mac", MachineWish::Update(newer())),
        ("mac", name("office")),
    ]);
    assert_eq!(desk.stored().name.as_deref(), Some("office"));
}

#[test]
fn the_end_of_the_run_is_not_put_off_by_an_update() {
    let lab = Lab::new();
    lab.unit.lives.set(true);
    lab.note.write(installing(newer())).unwrap();
    let mut desk = Desk::with(Some(lab.updates(Instant::now())));
    desk.server.stay(Some(POLL));
}

#[test]
fn wishes_right_after_each_other_are_taken_together() {
    let lab = Lab::new();
    let mut desk = Desk::with(Some(lab.updates(Instant::now())));
    let events = Arc::clone(&desk.server.events);
    let asker = thread::spawn(move || {
        events.wanted("mac", name("office"));
        thread::sleep(4 * POLL);
        events.wanted("mac", MachineWish::Update(newer()));
    });
    desk.takes(&[]);
    asker.join().unwrap();
    assert_eq!(desk.stored().name.as_deref(), Some("office"));
    assert_eq!(*lab.unit.started.borrow(), [newer()]);
}
