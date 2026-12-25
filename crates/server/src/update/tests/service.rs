use super::*;

pub const RESTART: &str = "systemctl --user restart magic-island-server.service";

fn updated() -> String {
    format!("updated from {PACKAGE_VERSION} to {}", next())
}

fn trying(version: Version) -> String {
    format!("trying {version}, this takes up to 15 seconds")
}

pub fn after_the_restart(states: &[(&'static str, usize)]) -> Machine {
    let mut words = vec!["active"];
    for (word, times) in states {
        words.extend(std::iter::repeat_n(*word, *times));
    }
    Machine::installed(&words)
}

#[test]
fn a_running_service_is_restarted_with_the_new_program() {
    for (case, machine, waited) in [
        ("at once", after_the_restart(&[("active", 1)]), 3_500),
        (
            "in the last moment",
            after_the_restart(&[("activating", 19), ("active", 1)]),
            13_000,
        ),
    ] {
        let report = GitHub::offering(next()).update(&machine, false).unwrap();
        assert_eq!(report.lines, [&updated(), "service: running"], "{case}");
        assert!(!report.has_problems, "{case}");
        assert_eq!(machine.program(), NEW_PROGRAM, "{case}");
        machine.assert_no_leftovers(case);
        assert_eq!(machine.calls("restart"), [RESTART], "{case}");
        assert_eq!(*machine.fake.said.borrow(), [trying(next())], "{case}");
        let waited = Duration::from_millis(waited);
        assert_eq!(machine.fake.waited.get(), waited, "{case}");
    }
}

#[test]
fn without_a_running_service_the_previous_program_stays_and_the_next_step_is_shown() {
    let start = "service: not running; start it: systemctl --user start magic-island-server";
    let without_a_unit = Machine::installed(&["active"]);
    fs::remove_file(without_a_unit.fake.places().unit).unwrap();
    let install = format!(
        "this file does not run as a service; to install it: {} install",
        without_a_unit.files().program.display()
    );
    for (case, machine, line, has_problems) in [
        ("stopped", Machine::installed(&["inactive"]), start, false),
        (
            "no answer",
            Machine::installed(&["surprise"]),
            "service: systemd does not answer: ; restart it yourself: systemctl --user restart magic-island-server",
            true,
        ),
        ("no unit", without_a_unit, &install, false),
    ] {
        let report = GitHub::offering(next()).update(&machine, false).unwrap();
        let files = machine.files();
        let stays = format!(
            "{PACKAGE_VERSION} stays in {} until {} has worked as a service",
            files.previous.display(),
            next()
        );
        assert_eq!(report.lines, [&updated(), line, &stays], "{case}");
        assert_eq!(report.has_problems, has_problems, "{case}");
        assert_eq!(machine.program(), NEW_PROGRAM, "{case}");
        let previous = fs::read_to_string(files.previous).unwrap();
        assert_eq!(previous, OLD_PROGRAM, "{case}");
        assert!(!files.staged.exists(), "{case}");
        assert!(machine.calls("restart").is_empty(), "{case}");
    }
}

#[test]
fn a_service_that_failed_gets_the_new_program_tried_too() {
    let machine = Machine::installed(&["failed", "active"]);
    let report = GitHub::offering(next()).update(&machine, false).unwrap();
    assert_eq!(report.lines, [&updated(), "service: running"]);
    assert_eq!(machine.program(), NEW_PROGRAM);
    machine.assert_no_leftovers("failed, then works");

    let machine = Machine::installed(&["failed"]);
    let refused = GitHub::offering(next()).update(&machine, false);
    assert!(refused.unwrap_err().contains("does not work here"));
    assert_eq!(machine.program(), OLD_PROGRAM);
}

#[test]
fn a_new_version_that_does_not_stay_up_gives_way_to_the_previous_one() {
    let version = next();
    let late = "the service did not start within 10 seconds";
    let died = "the service stopped right after the start";
    for (problem, end, machine) in [
        (
            late,
            "is back and running",
            after_the_restart(&[("failed", 20), ("active", 1)]),
        ),
        (
            died,
            "is back and running",
            after_the_restart(&[("active", 3), ("failed", 1), ("active", 1)]),
        ),
        (
            late,
            "is back, but the service did not start within 10 seconds",
            after_the_restart(&[("failed", 1)]),
        ),
    ] {
        let error = GitHub::offering(version)
            .update(&machine, false)
            .unwrap_err();
        assert_eq!(
            error,
            format!(
                "{version} does not work here: {problem}\n{PACKAGE_VERSION} {end}; see why: journalctl --user-unit magic-island-server"
            )
        );
        machine.assert_only_the_old_program(end);
        assert_eq!(machine.calls("restart"), [RESTART, RESTART]);
    }
}

#[test]
fn a_restart_that_systemd_refuses_brings_the_previous_program_back() {
    let mut machine = Machine::installed(&["active"]);
    machine.fake.failing.insert("restart", "no such unit");
    let error = GitHub::offering(next())
        .update(&machine, false)
        .unwrap_err();
    let refused = "systemctl --user restart magic-island-server.service failed: no such unit";
    assert_eq!(
        error,
        format!(
            "{} does not work here: {refused}\n{PACKAGE_VERSION} is back, but {refused}; see why: journalctl --user-unit magic-island-server",
            next()
        )
    );
    machine.assert_only_the_old_program("refused");
}

#[test]
fn a_previous_program_that_cannot_be_put_back_leaves_the_new_one_and_says_what_to_do() {
    let mut machine = after_the_restart(&[("failed", 1)]);
    let files = machine.files();
    machine.lost_at_restart = Some(files.previous.clone());
    let error = GitHub::offering(next())
        .update(&machine, false)
        .unwrap_err();
    assert_eq!(machine.program(), NEW_PROGRAM);
    assert_eq!(machine.calls("restart"), [RESTART]);
    let put_back = format!(
        "put it back yourself: mv {} {}, then systemctl --user restart magic-island-server",
        files.previous.display(),
        files.program.display()
    );
    assert!(error.contains("could not be put back: "), "{error}");
    assert!(error.ends_with(&put_back), "{error}");
}
