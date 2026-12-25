use magic_island_platform::HOME_VAR;

use super::*;
use crate::system::fake::Fake;

mod names;
mod removing;

const NEEDS_SYSTEMD: &str = "this command needs Linux with systemd";
const NO_BUS: &str = "Failed to connect to bus: No medium found";

fn asked(name: Option<&str>, accept: &[&str]) -> InstallRequest {
    InstallRequest {
        name: name.map(str::to_string),
        accept: accept.iter().map(|machine| machine.to_string()).collect(),
    }
}

fn accept_mac() -> InstallRequest {
    asked(None, &["macbook-pro"])
}

fn calls(system: &Fake, word: &str) -> usize {
    let calls = system.calls.borrow();
    calls.iter().filter(|call| call.contains(word)).count()
}

fn assert_untouched(system: &Fake) {
    let places = system.places();
    for file in [&places.program, &places.unit] {
        assert!(!file.exists(), "{}", file.display());
    }
    assert_eq!(calls(system, "--user"), 0);
}

#[test]
fn install_puts_everything_in_place_starts_the_service_and_checks_it() {
    let system = Fake::new();
    let report = install(&system, &accept_mac()).unwrap();
    let places = system.places();
    assert_eq!(fs::read_to_string(&places.program).unwrap(), "the program");
    assert!(!install_copy(&places.program).exists());
    assert_eq!(
        fs::read_to_string(&places.unit).unwrap(),
        unit_text(&system, &places.program)
    );
    assert_eq!(system.stored().name.as_deref(), Some("mini"));
    assert_eq!(system.stored().accept, ["macbook-pro"]);
    assert_eq!(
        report.lines,
        [
            &format!("program in {}", places.program.display()),
            &format!("settings in {}", places.settings.display()),
            &format!("service file in {}", places.unit.display()),
            "service known to systemd",
            "service enabled",
            "service restarted",
            "",
            crate::VERSION_LINE,
            "name: mini",
            "Tailscale: 100.64.1.2",
            "macbook-pro: 100.64.1.3",
            "agents: no logs found yet",
            "service: running",
            "on your other machines add: sn-machine",
        ]
    );
    assert!(!report.has_problems);
    let calls = system.calls.borrow();
    assert_eq!(
        calls[..5],
        [
            "systemctl --version",
            "systemctl --user daemon-reload",
            "systemctl --user enable magic-island-server.service",
            "systemctl --user restart magic-island-server.service",
            "loginctl --no-ask-password enable-linger ann",
        ]
    );
}

#[cfg(unix)]
#[test]
fn the_installed_program_may_be_run_by_everyone_and_written_by_the_user() {
    use std::os::unix::fs::PermissionsExt;
    let system = Fake::new();
    fs::set_permissions(&system.running, fs::Permissions::from_mode(0o700)).unwrap();
    install(&system, &accept_mac()).unwrap();
    let mode = fs::metadata(system.places().program).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o755);
}

#[test]
fn a_service_that_dies_after_the_start_is_not_called_running() {
    let system = Fake::new();
    system.answer_states(&["active", "active", "failed"]);
    let report = install(&system, &accept_mac()).unwrap();
    assert!(report.has_problems);
    let service = report.lines.iter().rev().nth(1).unwrap();
    assert!(
        service.starts_with("service: stopped by an error"),
        "{service}"
    );
}

#[test]
fn a_second_install_keeps_one_entry_per_machine_and_restarts_once() {
    let system = Fake::new();
    install(&system, &accept_mac()).unwrap();
    let unit = system.places().unit;
    fs::write(&unit, "old").unwrap();
    system.calls.borrow_mut().clear();

    install(&system, &asked(None, &["MacBook-Pro"])).unwrap();
    assert_eq!(system.stored().accept, ["macbook-pro"]);
    assert_ne!(fs::read_to_string(&unit).unwrap(), "old");
    assert_eq!(calls(&system, " restart "), 1);
}

#[test]
fn install_repairs_a_missing_program_and_a_missing_unit() {
    let system = Fake::new();
    let places = system.places();
    for lost in [&places.program, &places.unit] {
        install(&system, &accept_mac()).unwrap();
        fs::remove_file(lost).unwrap();
        install(&system, &asked(None, &[])).unwrap();
        assert!(lost.exists(), "{}", lost.display());
    }
}

#[test]
fn an_older_installed_program_is_replaced() {
    let system = Fake::new();
    let program = system.places().program;
    system.write(&program, "an older program");
    install(&system, &accept_mac()).unwrap();
    assert_eq!(fs::read_to_string(&program).unwrap(), "the program");
}

#[test]
fn a_copy_that_fails_leaves_the_installed_program_as_it_was() {
    let system = Fake::new();
    let program = system.places().program;
    system.write(&program, "an older program");
    fs::create_dir_all(install_copy(&program)).unwrap();
    install(&system, &accept_mac()).unwrap_err();
    assert_eq!(fs::read_to_string(&program).unwrap(), "an older program");
}

#[test]
fn the_version_before_an_update_goes_only_when_the_installed_one_runs() {
    let states: [(&[&str], bool); 3] = [
        (&["active"], false),
        (&["active", "active", "failed"], true),
        (&["inactive"], true),
    ];
    for (states, stays) in states {
        let system = Fake::new();
        let before_the_update = previous(&system.places().program);
        system.write(&before_the_update, "the version before");
        system.answer_states(states);
        install(&system, &accept_mac()).unwrap();
        assert_eq!(before_the_update.exists(), stays, "{states:?}");
    }
}

fn assert_only_the_copy_is_skipped(system: &Fake) {
    let places = system.places();
    fs::create_dir_all(install_copy(&places.program)).unwrap();
    install(system, &accept_mac()).unwrap();
    assert_eq!(
        fs::read_to_string(&places.program).unwrap(),
        "the installed program"
    );
    assert!(places.unit.exists());
    assert_eq!(system.stored().accept, ["macbook-pro"]);
    assert_eq!(calls(system, " restart "), 1);
}

#[test]
fn install_from_the_installed_program_does_everything_but_the_copy() {
    let mut system = Fake::new();
    system.running = system.places().program;
    system.write(&system.running, "the installed program");
    assert_only_the_copy_is_skipped(&system);
}

#[cfg(unix)]
#[test]
fn install_through_a_symlink_to_the_installed_program_does_not_copy() {
    let mut system = Fake::new();
    let program = system.places().program;
    system.write(&program, "the installed program");
    system.running = system.root.join("link");
    std::os::unix::fs::symlink(&program, &system.running).unwrap();
    assert_only_the_copy_is_skipped(&system);
}

#[test]
fn a_failed_step_says_what_failed_and_what_is_done_and_stops() {
    type Breaking = fn(&mut Fake, &Places);
    let steps: [(Breaking, &str, &str, usize); 6] = [
        (
            |_, places| fs::create_dir_all(install_copy(&places.program)).unwrap(),
            "cannot write PROGRAM: ",
            "Nothing was changed.",
            0,
        ),
        (
            |_, places| fs::create_dir_all(beside(&places.settings)).unwrap(),
            "cannot write SETTINGS: ",
            "Already done: program in PROGRAM.",
            0,
        ),
        (
            |_, places| fs::create_dir_all(beside(&places.unit)).unwrap(),
            "cannot write UNIT: ",
            "Already done: program in PROGRAM; settings in SETTINGS.",
            0,
        ),
        (
            |system, _| {
                system.failing.insert("daemon-reload", NO_BUS);
            },
            "systemctl --user daemon-reload failed: Failed to connect to bus: No medium found\n",
            "Already done: program in PROGRAM; settings in SETTINGS; service file in UNIT.",
            1,
        ),
        (
            |system, _| {
                system.failing.insert(" enable ", "no");
            },
            "systemctl --user enable magic-island-server.service failed: no\n",
            "; service known to systemd.",
            2,
        ),
        (
            |system, _| {
                system.failing.insert(" restart ", "no");
            },
            "systemctl --user restart magic-island-server.service failed: no\n",
            "; service enabled.",
            3,
        ),
    ];
    for (break_it, failure, done, calls_made) in steps {
        let mut system = Fake::new();
        let places = system.places();
        break_it(&mut system, &places);
        let error = install(&system, &accept_mac()).unwrap_err();
        let named = |text: &str| {
            text.replace("PROGRAM", &places.program.display().to_string())
                .replace("SETTINGS", &places.settings.display().to_string())
                .replace("UNIT", &places.unit.display().to_string())
        };
        assert!(error.starts_with(&named(failure)), "{error}");
        assert!(error.contains(&named(done)), "{error}");
        assert_eq!(calls(&system, "--user"), calls_made, "{error}");
    }
}

fn beside(file: &Path) -> std::path::PathBuf {
    let mut name = file.file_name().unwrap().to_os_string();
    name.push(".tmp");
    file.with_file_name(name)
}

#[test]
fn other_settings_stay_and_a_broken_file_is_not_touched() {
    let system = Fake::new();
    let settings = system.places().settings;
    system.write(
        &settings,
        "show_speed = true\nfuture = 1\n[sync]\nport = 47699\n",
    );
    install(&system, &accept_mac()).unwrap();
    let text = fs::read_to_string(&settings).unwrap();
    assert!(text.contains("show_speed = true") && text.contains("future = 1"));
    assert_eq!(system.stored().port, Some(47699));

    let system = Fake::new();
    let settings = system.places().settings;
    system.write(&settings, "[sync\n");
    let error = install(&system, &accept_mac()).unwrap_err();
    assert!(error.contains("TOML parse error at line 1"), "{error}");
    assert_eq!(fs::read_to_string(&settings).unwrap(), "[sync\n");
    assert_untouched(&system);
}

#[test]
fn settings_that_already_fit_are_not_rewritten() {
    let system = Fake::new();
    let settings = system.places().settings;
    let text = "# mine\n[sync]\nname = \"mini\"\naccept = [\"macbook-pro\"]\n";
    system.write(&settings, text);
    install(&system, &accept_mac()).unwrap();
    assert_eq!(fs::read_to_string(&settings).unwrap(), text);
}

#[test]
fn a_refused_linger_is_a_hint_unless_it_is_already_on() {
    for (lingers, hints) in [(false, 1), (true, 0)] {
        let mut system = Fake::new();
        system.failing.insert("enable-linger", "Access denied");
        system.lingers = lingers;
        let report = install(&system, &accept_mac()).unwrap();
        assert!(!report.has_problems);
        let hint = "the server stops when you log out; to keep it running: sudo loginctl enable-linger ann";
        let found = report.lines.iter().filter(|line| *line == hint).count();
        assert_eq!(found, hints, "{:?}", report.lines);
    }
}

#[test]
fn sudo_a_missing_systemd_and_a_missing_home_stop_both_commands() {
    type Breaking = fn(&mut Fake);
    let refusals: [(Breaking, [&str; 2]); 3] = [
        (
            |system| drop(system.variables.insert("SUDO_USER", "ann".into())),
            [
                "run it without sudo: magic-island-server install",
                "run it without sudo: magic-island-server uninstall",
            ],
        ),
        (
            |system| system.absent.push("systemctl"),
            [NEEDS_SYSTEMD, NEEDS_SYSTEMD],
        ),
        (
            |system| drop(system.variables.remove(HOME_VAR)),
            ["HOME is not set to a folder; log in as the user who runs the agents"; 2],
        ),
    ];
    for (break_it, [no_install, no_uninstall]) in refusals {
        let mut system = Fake::new();
        break_it(&mut system);
        assert_eq!(install(&system, &accept_mac()).unwrap_err(), no_install);
        assert_eq!(uninstall(&system).unwrap_err(), no_uninstall);
        system
            .variables
            .insert(HOME_VAR, system.root.clone().into());
        assert_untouched(&system);
    }
}
