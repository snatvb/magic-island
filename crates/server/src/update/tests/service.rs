use super::*;

const RESTART: &str = "systemctl --user restart magic-island-server.service";

fn updated() -> String {
    format!("updated from {PACKAGE_VERSION} to {}", next())
}

fn after_the_restart(states: &[(&'static str, usize)]) -> Machine {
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
        let waited = Duration::from_millis(waited);
        assert_eq!(machine.fake.waited.get(), waited, "{case}");
    }
}

#[test]
fn a_service_that_did_not_run_is_not_started_but_the_way_to_start_it_is_shown() {
    let start = "service: not running; start it: systemctl --user start magic-island-server";
    for (word, line, has_problems) in [
        ("inactive", start, false),
        ("failed", start, false),
        (
            "surprise",
            "service: systemd does not answer: ; restart it yourself: systemctl --user restart magic-island-server",
            true,
        ),
    ] {
        let machine = Machine::installed(&[word]);
        let report = GitHub::offering(next()).update(&machine, false).unwrap();
        assert_eq!(report.lines, [&updated(), line], "{word}");
        assert_eq!(report.has_problems, has_problems, "{word}");
        assert_eq!(machine.program(), NEW_PROGRAM, "{word}");
        machine.assert_no_leftovers(word);
        assert!(machine.calls("restart").is_empty(), "{word}");
    }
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
