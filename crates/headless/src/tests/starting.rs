use super::*;

use crate::{StartError, run_on};

fn exit_code(options: &Options) -> i32 {
    run_on(options, None, LocalNetwork::new(), TIMINGS)
}

#[test]
fn a_refusal_says_what_to_do_and_ends_with_code_2() {
    let cases = [
        ("[sync]\nname = \"mini\"\n", "no other machine is listed"),
        (
            "[sync]\nname = \"mini\"\nenabled = false\naccept = [\"mac\"]\n",
            "set enabled = true in [sync]",
        ),
        ("[sync]\naccept = [\"mac\"]\n", "set name in [sync]"),
        (
            "[sync]\nname = \"a/b\"\nconnect = [\"mac\"]\n",
            "set name in [sync]",
        ),
        ("", "set name in [sync]"),
        ("not toml", "is invalid"),
    ];
    log_text();
    for (settings, sentence) in cases {
        let folder = Folder::new();
        let options = folder.options(settings, &["--no-limits", "--exit-after", "0"]);
        assert_eq!(exit_code(&options), 2, "{settings}");
        let log = log_text();
        let file = folder.settings_file().display().to_string();
        let own_lines: Vec<&str> = log.lines().filter(|line| line.contains(&file)).collect();
        assert!(
            own_lines.iter().any(|line| line.contains(sentence)),
            "{settings}: {own_lines:?}"
        );
        assert!(
            own_lines.last().unwrap().contains("cannot start: "),
            "{settings}: {own_lines:?}"
        );
    }
}

#[test]
fn settings_that_cannot_be_read_are_the_reason_and_the_only_one() {
    let folder = Folder::new();
    let options = folder.options("[[[", &["--no-limits", "--exit-after", "0"]);
    log_text();
    assert_eq!(exit_code(&options), 2);
    let file = folder.settings_file().display().to_string();
    let log = log_text();
    let own_lines: Vec<&str> = log.lines().filter(|line| line.contains(&file)).collect();
    assert_eq!(own_lines.len(), 1, "{own_lines:?}");
    let reason = format!("cannot start: settings {file}: settings.toml is invalid: ");
    assert!(own_lines[0].contains(&reason), "{own_lines:?}");
    assert!(!log.contains("using defaults"), "it does not run: {log}");
}

#[test]
fn it_does_not_start_beside_the_app_with_the_same_settings_file() {
    let folder = Folder::new();
    let settings = format!("[sync]\nname = \"mini\"\nport = {PORT}\naccept = [\"mac\"]\n");
    let options = folder.options(&settings, &["--no-limits", "--exit-after", "0"]);
    let name = magic_island_store::instance_name(Some(&folder.settings_file()));
    let app = magic_island_platform::instance::claim_instance(&name)
        .unwrap()
        .expect("nobody else has this file");
    log_text();
    assert_eq!(exit_code(&options), 2);
    let file = folder.settings_file().display().to_string();
    let told = |line: &str| line.contains(&file) && line.contains("already runs");
    assert!(log_text().lines().any(told));
    drop(app);
    assert_eq!(exit_code(&options), 0, "it runs until --exit-after");
}

#[test]
fn any_other_failure_ends_with_code_1() {
    let failed = StartError::failed("no logs folder");
    assert_eq!(failed.exit_code, 1);
    assert_eq!(failed.reason, "no logs folder");
}
