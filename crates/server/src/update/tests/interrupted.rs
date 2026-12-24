use super::service::{RESTART, after_the_restart};
use super::*;
use crate::system::install_copy;

fn trying() -> String {
    format!("trying {PACKAGE_VERSION}, this takes up to 15 seconds")
}

fn interrupted_after_the_rename(machine: Machine) -> Machine {
    fs::write(&machine.fake.running, NEW_PROGRAM).unwrap();
    fs::write(machine.files().previous, OLD_PROGRAM).unwrap();
    machine
}

fn nothing_newer() -> GitHub {
    GitHub::offering(current_version())
}

#[test]
fn an_interrupted_update_is_finished_before_a_new_one() {
    for machine in [
        after_the_restart(&[("active", 1)]),
        Machine::installed(&["failed", "active"]),
        Machine::installed(&["activating", "active"]),
    ] {
        let machine = interrupted_after_the_rename(machine);
        let github = nothing_newer();
        let report = github.update(&machine, true).unwrap();
        assert_eq!(
            report.lines,
            [format!("{PACKAGE_VERSION} is the latest")],
            "the update goes on"
        );
        assert_eq!(
            *machine.fake.said.borrow(),
            [
                trying(),
                format!("{PACKAGE_VERSION} works, the update to it is finished"),
            ]
        );
        assert_eq!(machine.calls("restart"), [RESTART]);
        assert_eq!(machine.program(), NEW_PROGRAM);
        machine.assert_no_leftovers("finished");
    }
}

#[test]
fn an_interrupted_update_to_a_version_that_does_not_work_goes_back() {
    let machine = Machine::installed(&["failed", "active", "failed", "active"]);
    let machine = interrupted_after_the_rename(machine);
    let half_a_copy = install_copy(&machine.fake.running);
    fs::write(half_a_copy, "left by an interrupted install").unwrap();
    let github = GitHub::offering(next());
    let error = github.update(&machine, false).unwrap_err();
    assert_eq!(
        error,
        format!(
            "{PACKAGE_VERSION} does not work here: the service stopped right after the start\nthe previous version is back and running; see why: journalctl --user-unit magic-island-server"
        )
    );
    machine.assert_only_the_old_program("went back");
    assert_eq!(machine.calls("restart"), [RESTART, RESTART]);
    assert!(github.asked.borrow().is_empty());
}

#[test]
fn nothing_is_tried_in_another_folder_or_after_an_interrupt_before_the_rename() {
    let another_folder = || {
        let mut machine = Machine::installed(&["active"]);
        machine.fake.running = machine.fake.root.join("downloaded");
        machine
    };
    for (case, machine, has_new) in [
        ("another folder", another_folder(), false),
        ("before the rename", Machine::installed(&["failed"]), true),
    ] {
        let machine = interrupted_after_the_rename(machine);
        let files = machine.files();
        if has_new {
            fs::write(&files.staged, "half a program").unwrap();
        }
        nothing_newer().update(&machine, false).unwrap();
        assert!(!files.previous.exists(), "{case}");
        assert_eq!(machine.program(), NEW_PROGRAM, "{case}");
        assert!(machine.calls("restart").is_empty(), "{case}");
        assert!(machine.fake.said.borrow().is_empty(), "{case}");
    }
}

#[test]
fn the_previous_program_stays_while_nobody_knows_whether_the_new_one_works() {
    let without_a_unit = Machine::installed(&["active"]);
    fs::remove_file(without_a_unit.fake.places().unit).unwrap();
    let install = format!(
        "there is no service here\ninstall it and run this again: {} install",
        without_a_unit.files().program.display()
    );
    let mut without_a_bus = Machine::installed(&["active"]);
    without_a_bus.fake.failing.insert("is-active", "no bus");
    for (machine, run_again) in [
        (
            Machine::installed(&["inactive"]),
            "the service is stopped\nstart it and run this again: systemctl --user start magic-island-server",
        ),
        (without_a_unit, &install),
        (
            without_a_bus,
            "systemd does not answer: no bus\nlog in as the user of the service and run this again",
        ),
    ] {
        let machine = interrupted_after_the_rename(machine);
        let github = GitHub::offering(next());
        let previous = machine.files().previous;
        assert_eq!(
            github.update(&machine, false).unwrap_err(),
            format!(
                "{PACKAGE_VERSION} has not worked as a service yet, and {run_again}\nor go back to the version before: {} install",
                previous.display()
            )
        );
        assert_eq!(fs::read_to_string(previous).unwrap(), OLD_PROGRAM);
        assert_eq!(machine.program(), NEW_PROGRAM);
        assert!(machine.calls("restart").is_empty());
        assert!(github.asked.borrow().is_empty());
    }
}

#[test]
fn a_bad_version_installed_while_the_service_was_stopped_gives_way_at_the_next_update() {
    let machine = Machine::installed(&["inactive"]);
    GitHub::offering(next()).update(&machine, false).unwrap();
    assert_eq!(machine.program(), NEW_PROGRAM);

    machine
        .fake
        .answer_states(&["failed", "active", "failed", "active"]);
    nothing_newer().update(&machine, false).unwrap_err();
    machine.assert_only_the_old_program("the service was started and died");
}

#[test]
fn a_copy_the_user_made_is_no_interrupted_update() {
    let machine = Machine::installed(&["active"]);
    let copies = ["old", "copy"].map(|name| machine.fake.running.with_extension(name));
    for copy in &copies {
        fs::write(copy, OLD_PROGRAM).unwrap();
    }
    nothing_newer().update(&machine, false).unwrap();
    assert!(copies.iter().all(|copy| copy.exists()));
    assert!(machine.calls("restart").is_empty());
}

#[test]
fn the_previous_program_does_not_update_itself() {
    let mut machine = interrupted_after_the_rename(Machine::installed(&["failed"]));
    let previous = machine.files().previous;
    machine.fake.running = previous.clone();
    let path = previous.display();
    assert_eq!(
        nothing_newer().update(&machine, false).unwrap_err(),
        format!(
            "{path} is the version before an unfinished update; to go back to it: {path} install"
        )
    );
    assert_eq!(fs::read_to_string(previous).unwrap(), OLD_PROGRAM);
}

#[test]
fn a_service_that_still_runs_an_older_program_is_restarted_when_nothing_is_newer() {
    let older = "the service still ran an older version; ";
    for (states, line, has_problems) in [
        (
            vec!["active"],
            format!("now it runs {PACKAGE_VERSION}"),
            false,
        ),
        (
            vec!["active", "active", "failed"],
            format!(
                "{PACKAGE_VERSION} does not work here: the service stopped right after the start; see why: journalctl --user-unit magic-island-server"
            ),
            true,
        ),
    ] {
        let mut machine = Machine::installed(&states);
        machine.fake.program_link = "/bin/magic-island-server (deleted)";
        let report = nothing_newer().update(&machine, true).unwrap();
        assert_eq!(
            report.lines,
            [
                format!("{PACKAGE_VERSION} is the latest"),
                format!("{older}{line}"),
            ]
        );
        assert_eq!(report.has_problems, has_problems);
        assert_eq!(*machine.fake.said.borrow(), [trying()]);
        assert_eq!(machine.calls("restart"), [RESTART]);
        machine.assert_only_the_old_program(&line);
    }
}

#[test]
fn an_older_service_of_another_file_is_left_alone() {
    let mut machine = Machine::installed(&["active"]);
    machine.fake.program_link = "/bin/magic-island-server (deleted)";
    machine.fake.running = machine.fake.root.join("downloaded");
    let report = nothing_newer().update(&machine, true).unwrap();
    assert_eq!(report.lines, [format!("{PACKAGE_VERSION} is the latest")]);
    assert!(machine.calls("restart").is_empty());
}
