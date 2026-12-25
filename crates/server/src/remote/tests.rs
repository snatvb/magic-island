use std::fs;

use super::*;
use crate::system::fake::Fake;

const PROCESS: u32 = 42;
const VERSION: Version = Version {
    major: 1,
    minor: 2,
    patch: 3,
};

fn service() -> Fake {
    let mut system = Fake::new();
    let program = system.places().program;
    system.write(&program, "the program");
    system.running = program;
    system
}

fn takes_updates(system: &Fake, process: u32) -> bool {
    TransientUnit::for_the_service(system, process).is_some()
}

#[test]
fn only_the_installed_service_beside_systemd_run_takes_updates() {
    assert!(takes_updates(&service(), PROCESS));

    assert!(!takes_updates(&service(), PROCESS + 1), "run by hand");

    let mut elsewhere = service();
    elsewhere.running = elsewhere.root.join("downloaded");
    assert!(!takes_updates(&elsewhere, PROCESS), "another file");

    let mut stopped = service();
    stopped.main_pid = "0";
    assert!(!takes_updates(&stopped, 0), "no service runs");

    let mut without_systemd_run = service();
    without_systemd_run.absent.push("systemd-run");
    assert!(!takes_updates(&without_systemd_run, PROCESS));

    let mut broken = service();
    broken.failing.insert("systemd-run --version", "broken");
    assert!(!takes_updates(&broken, PROCESS));

    let replaced = service();
    fs::remove_file(&replaced.running).unwrap();
    assert!(!takes_updates(&replaced, PROCESS), "the file is gone");
}

#[test]
fn the_update_starts_in_a_unit_of_its_own_with_the_variables_of_the_service() {
    let mut system = service();
    for (name, value) in [
        ("PATH", "/a b:/usr/bin"),
        ("XDG_DATA_HOME", "/data"),
        ("CODEX_HOME", ""),
        ("API_KEY", "secret"),
    ] {
        system.variables.insert(name, value.into());
    }
    let program = PathBuf::from("/home/a b/magic-island-server");
    let updater = TransientUnit {
        system: &system,
        program,
    };
    updater.start(VERSION).unwrap();
    assert_eq!(
        *system.calls.borrow(),
        [
            "systemd-run --user --collect --quiet --unit=magic-island-server-update --setenv=PATH=/a b:/usr/bin --setenv=XDG_DATA_HOME=/data /home/a b/magic-island-server update --to 1.2.3"
        ]
    );
}

#[test]
fn a_unit_that_cannot_start_gives_the_reason() {
    let mut absent = service();
    absent.absent.push("systemd-run");
    let mut refused = service();
    refused.failing.insert("--unit", "no bus");
    for (system, reason) in [
        (absent, "systemd-run does not start: "),
        (refused, "systemd-run failed: no bus"),
    ] {
        let updater = TransientUnit {
            system: &system,
            program: PathBuf::from("/program"),
        };
        let error = updater.start(VERSION).unwrap_err();
        assert!(error.starts_with(reason), "{error}");
    }
}

#[test]
fn an_update_goes_on_while_its_unit_lives() {
    for (state, lives) in [
        ("active", true),
        ("activating", true),
        ("deactivating", true),
        ("inactive", false),
        ("failed", false),
        ("", false),
    ] {
        let system = service();
        system.answer_states(&[state]);
        let updater = TransientUnit {
            system: &system,
            program: PathBuf::from("/program"),
        };
        assert_eq!(updater.is_updating(), lives, "{state}");
        assert_eq!(
            *system.calls.borrow(),
            ["systemctl --user is-active magic-island-server-update"]
        );
    }
}
