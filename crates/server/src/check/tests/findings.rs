use magic_island_update::{UpdateFailure, UpdateProgress, Version};

use super::*;
use crate::system::{LimitProgram, previous, staged};

fn assert_fine(system: &Fake, service_line: &str) {
    let report = checked(system);
    assert!(!report.has_problems, "{:?}", report.lines);
    assert_eq!(report.lines.iter().rev().nth(1).unwrap(), service_line);
}

#[test]
fn a_service_that_still_runs_an_older_program_is_a_problem() {
    let mut system = installed(SERVED);
    system.program_link = "/bin/magic-island-server (deleted)";
    let line = "service: running an older version; restart it: systemctl --user restart magic-island-server";
    assert_problem(&system, line);
    let lines = checked(&system).lines;
    assert_eq!(
        lines[0],
        format!(
            "{VERSION_LINE} is the version of {}, not of the running service",
            system.running.display()
        )
    );
    assert!(!lines.contains(&"service: running".into()));
}

#[test]
fn an_interrupted_update_is_a_problem_while_the_service_is_down() {
    let finish = "finish it: magic-island-server update";
    let start_and_finish = "start the service, then finish it: magic-island-server update";
    for (state, has_new, how) in [
        ("failed", false, Some(finish)),
        ("inactive", false, Some(start_and_finish)),
        ("active", false, None),
        ("failed", true, None),
    ] {
        let system = installed(SERVED);
        system.answer_states(&[state]);
        let program = system.places().program;
        system.write(&previous(&program), "");
        if has_new {
            system.write(&staged(&program), "");
        }
        let lines = checked(&system).lines;
        let told = "the last update is not finished; ";
        let told = lines.iter().find_map(|line| line.strip_prefix(told));
        assert_eq!(told, how, "{state} {has_new}");
    }
}

struct Shell {
    system: Fake,
}

impl Shell {
    fn beside_a_service_with(folder: &str) -> Shell {
        let mut system = installed(SERVED);
        fs::create_dir_all(system.root.join(".claude/projects")).unwrap();
        let path = system.root.join(folder);
        system.environment = format!("OLDPATH=/x\0PATH={}\0LANG=C\0", path.display());
        Shell { system }
    }

    fn put_claude_in(&self, folder: &str) -> PathBuf {
        let name = format!("claude{}", std::env::consts::EXE_SUFFIX);
        let program = self.system.root.join(folder).join(name);
        self.system.write(&program, "");
        program
    }

    fn assert_limits(mut self, seen: Option<PathBuf>, terminal: &str, limits: &str) {
        let path = self.system.root.join(terminal).into_os_string();
        self.system.variables.insert("PATH", path);
        self.system.programs.push(LimitProgram {
            provider: Provider::Claude,
            name: "claude".to_string(),
            program: seen,
        });
        let report = checked(&self.system);
        let line = format!("Claude: logs found, limits: claude {limits}");
        assert!(report.lines.contains(&line), "{line}: {:?}", report.lines);
        assert!(!report.has_problems);
    }
}

#[test]
fn a_program_is_found_only_when_the_service_finds_it() {
    const ONLY_HERE: &str =
        "found here, but not by the service; run magic-island-server install again";

    let same_folder = Shell::beside_a_service_with("node");
    let program = same_folder.put_claude_in("node");
    same_folder.assert_limits(Some(program), "node", "found");

    let moved = Shell::beside_a_service_with("old node");
    let program = moved.put_claude_in("node");
    moved.assert_limits(Some(program), "node", ONLY_HERE);

    let in_both = Shell::beside_a_service_with("old node");
    in_both.put_claude_in("old node");
    let program = in_both.put_claude_in("node");
    in_both.assert_limits(Some(program), "node", "found");

    let in_a_runtime_folder = Shell::beside_a_service_with("node");
    let program = in_a_runtime_folder.put_claude_in("runtime");
    in_a_runtime_folder.assert_limits(Some(program), "node", "found");

    let in_the_home_folder = Shell::beside_a_service_with("node");
    let program = in_the_home_folder.put_claude_in(".local/bin");
    in_the_home_folder.assert_limits(Some(program), ".local/bin", "found");

    let only_for_the_service = Shell::beside_a_service_with("node");
    only_for_the_service.put_claude_in("node");
    only_for_the_service.assert_limits(None, "elsewhere", "found");

    Shell::beside_a_service_with("node").assert_limits(None, "node", "not found");

    let mut unreadable = Shell::beside_a_service_with("old node");
    unreadable
        .system
        .failing
        .insert("cat ", "Permission denied");
    let program = unreadable.put_claude_in("node");
    unreadable.assert_limits(Some(program), "node", "found");
}

#[test]
fn a_server_that_cannot_listen_is_a_problem() {
    let taken = "12:00:00 sync: cannot listen on port 47615: address in use\n";
    let mut system = installed(SERVED);
    system.journal = taken;
    assert_problem(&system, "cannot listen on port 47615: address in use");

    system.journal = "12:00:00 sync: listening on port 47615\n";
    assert_fine(&system, "service: running");

    system.journal = taken;
    system.absent = vec!["journalctl"];
    assert_fine(&system, "service: running");

    let mut only_connects = installed("[sync]\nname = \"mini\"\nconnect = [\"macbook-pro\"]\n");
    only_connects.journal = taken;
    assert_fine(&only_connects, "service: running");

    let mut stopped = installed(SERVED);
    stopped.journal = taken;
    stopped.answer_states(&["inactive"]);
    let lines = checked(&stopped).lines;
    assert!(!lines.iter().any(|line| line.contains("cannot listen")));
}

#[test]
fn machines_of_both_lists_are_shown_once() {
    let system = installed(
        "[sync]\nname = \"mini\"\nconnect = [\"macbook-pro\"]\naccept = [\"MacBook-Pro\", \"gone\"]\n",
    );
    let lines = checked(&system).lines;
    assert_eq!(
        lines[3..5],
        [
            "macbook-pro: 100.64.1.3",
            "gone: not found in Tailscale; tailscale status shows the names"
        ]
    );
}

#[test]
fn logs_are_found_only_where_the_agent_is_read_from() {
    for (home, logs, agent) in [
        (".claude", ".claude/projects", Provider::Claude),
        (".codex", ".codex/sessions", Provider::Codex),
        (
            ".gemini",
            ".gemini/antigravity/conversations",
            Provider::Antigravity,
        ),
        (
            ".gemini",
            ".gemini/antigravity-cli/conversations",
            Provider::Antigravity,
        ),
        (".grok", ".grok/agent-host/sessions", Provider::Grok),
    ] {
        let system = installed(SERVED);
        let says_found = || {
            let lines = checked(&system).lines;
            let start = format!("{}: logs found", agent.name());
            lines.iter().any(|line| line.starts_with(&start))
        };
        fs::create_dir_all(system.root.join(home)).unwrap();
        assert!(!says_found(), "{home}");
        fs::create_dir_all(system.root.join(logs)).unwrap();
        assert!(says_found(), "{logs}");
    }
}

#[test]
fn a_failed_update_to_a_newer_version_is_a_problem() {
    let newer = Version {
        major: own_version().major + 1,
        ..own_version()
    };
    let failed = UpdateStep::Failed(UpdateFailure::Signature);
    let problem = format!("the last update to {newer} failed: its signature is wrong");
    for (version, step, is_shown) in [
        (newer, failed, true),
        (own_version(), failed, false),
        (newer, UpdateStep::Installing, false),
    ] {
        let system = installed(SERVED);
        let told = UpdateProgress { version, step };
        update_note(&system).write(told).unwrap();
        let report = checked(&system);
        assert_eq!(report.lines.contains(&problem), is_shown, "{told:?}");
        assert_eq!(report.has_problems, is_shown, "{told:?}");
        assert_eq!(update_note(&system).read(), Some(told), "only looked at");
    }
}
