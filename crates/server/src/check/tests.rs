use std::fs;

use magic_island_platform::HOME_VAR;

use super::*;
use crate::system::fake::Fake;

mod findings;
mod tailscale_name;

const SERVED: &str = "[sync]\nname = \"mini\"\naccept = [\"macbook-pro\"]\n";

fn installed(settings: &str) -> Fake {
    let system = Fake::new();
    let places = system.places();
    system.write(&places.unit, "");
    system.write(&places.settings, settings);
    system
}

fn checked(system: &Fake) -> Report {
    check(system).unwrap()
}

fn assert_problem(system: &Fake, line: &str) {
    let report = checked(system);
    assert!(report.has_problems, "{:?}", report.lines);
    assert!(
        report.lines.iter().any(|found| found == line),
        "{line}: {:?}",
        report.lines
    );
}

#[test]
fn a_working_server_is_described_line_by_line() {
    let mut system = installed(SERVED);
    fs::create_dir_all(system.root.join(".claude/projects/secret-project")).unwrap();
    fs::create_dir_all(system.root.join(".codex/sessions/secret-session")).unwrap();
    system.write(
        &system.root.join(".local/share/opencode/opencode.db"),
        "secret title",
    );
    system.has_program(Provider::Claude, "claude", true);
    system.has_program(Provider::Codex, "codex", false);
    let report = checked(&system);
    assert_eq!(
        report.lines,
        [
            VERSION_LINE,
            "name: mini",
            "Tailscale: 100.64.1.2",
            "macbook-pro: 100.64.1.3",
            "Claude: logs found, limits: claude found",
            "OpenCode: logs found",
            "Codex: logs found, limits: codex not found",
            "service: running",
            "on your other machines add: sn-machine",
        ]
    );
    assert!(!report.has_problems);
    assert_eq!(
        *system.calls.borrow(),
        [
            "systemctl --user is-active magic-island-server.service",
            "systemctl --user show --property=MainPID --value magic-island-server.service",
            "readlink /proc/42/exe",
            "systemctl --user show --property=MainPID --value magic-island-server.service",
            "cat /proc/42/environ",
            "journalctl --user-unit magic-island-server --grep sync: (listening|cannot listen) on port --lines 1 --output cat",
            "tailscale status --json --peers=false",
        ],
        "no agent program is started"
    );
}

#[test]
fn one_found_machine_of_two_is_enough() {
    let system = installed("[sync]\nname = \"mini\"\naccept = [\"gone\", \"macbook-pro\"]\n");
    let report = checked(&system);
    assert!(!report.has_problems);
    assert!(
        report
            .lines
            .contains(&"gone: not found in Tailscale; tailscale status shows the names".into())
    );
}

#[test]
fn settings_without_a_name_or_a_reachable_machine_are_problems() {
    for (settings, line) in [
        (
            "[sync]\naccept = [\"macbook-pro\"]\n",
            "name: not set; run magic-island-server install --name NAME",
        ),
        (
            "[sync]\nname = \"mini\"\n",
            "no machine may connect; run magic-island-server install --accept MACHINE",
        ),
        (
            "[sync]\nname = \"mini\"\naccept = [\"gone\"]\n",
            "gone: not found in Tailscale; tailscale status shows the names",
        ),
    ] {
        assert_problem(&installed(settings), line);
    }
}

#[test]
fn a_broken_settings_file_is_named_with_the_line_of_the_mistake() {
    let system = installed("[sync\nname = 1\n");
    let file = system.places().settings;
    assert_problem(
        &system,
        &format!(
            "settings: {}: settings.toml is invalid: TOML parse error at line 1, column 6; fix the file or remove it",
            file.display()
        ),
    );
}

#[test]
fn a_stopped_tailscale_is_a_problem() {
    let mut system = installed(SERVED);
    system.tailnet = None;
    assert_problem(
        &system,
        "Tailscale is not running; start it: sudo tailscale up",
    );
}

#[test]
fn a_stopped_service_is_a_problem_with_a_next_step() {
    let system = installed(SERVED);
    system.answer_states(&["inactive"]);
    assert_problem(
        &system,
        "service: stopped; start it: systemctl --user start magic-island-server",
    );
}

#[test]
fn a_service_stopped_by_an_error_gives_its_last_reason_and_the_command_for_more() {
    let see_more = "; see more: journalctl --user-unit magic-island-server";
    let refused_twice = "12:00:01 cannot start: old reason\nStarted Magic Island server.\n12:00:09 cannot start: sharing is off; set enabled = true\nMain process exited, status=2\n";
    for (journal, absent, reason) in [
        (
            refused_twice,
            vec![],
            ": sharing is off; set enabled = true",
        ),
        ("Main process exited, status=1\n", vec![], ""),
        (refused_twice, vec!["journalctl"], ""),
    ] {
        let mut system = installed(SERVED);
        system.answer_states(&["failed"]);
        system.journal = journal;
        system.absent = absent;
        assert_problem(
            &system,
            &format!("service: stopped by an error{reason}{see_more}"),
        );
        assert_eq!(
            system.calls.borrow().iter().rev().nth(1).unwrap(),
            "journalctl --user-unit magic-island-server --lines 20 --output cat"
        );
    }
}

#[test]
fn a_missing_service_and_a_silent_systemd_are_problems() {
    let system = installed(SERVED);
    fs::remove_file(system.places().unit).unwrap();
    assert_problem(
        &system,
        "service: not installed; run magic-island-server install",
    );

    let mut system = installed(SERVED);
    system
        .failing
        .insert("is-active", "Failed to connect to bus: No medium found");
    assert_problem(
        &system,
        "service: systemd does not answer: Failed to connect to bus: No medium found",
    );
}

#[test]
fn a_machine_without_agents_says_so_and_is_fine() {
    let report = checked(&installed(SERVED));
    assert!(!report.has_problems);
    assert!(report.lines.contains(&"agents: no logs found yet".into()));
}

#[test]
fn an_agent_whose_program_is_unknown_has_no_limits() {
    let system = installed(SERVED);
    fs::create_dir_all(system.root.join(".gemini/antigravity/conversations")).unwrap();
    let line = "Antigravity: logs found, limits: antigravity not found";
    assert!(checked(&system).lines.contains(&line.into()));
}

#[test]
fn check_without_a_home_folder_says_what_to_do() {
    for home in [None, Some(""), Some("relative")] {
        let mut system = Fake::new();
        let config = system.root.clone().into_os_string();
        system.variables.insert("XDG_CONFIG_HOME", config);
        system.variables.remove(HOME_VAR);
        if let Some(home) = home {
            system.variables.insert(HOME_VAR, home.into());
        }
        assert_eq!(
            check(&system).unwrap_err(),
            "HOME is not set to a folder; log in as the user who runs the agents"
        );
    }
}
