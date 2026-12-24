use super::*;

fn assert_refused(case: &str, machine: &Machine, github: &GitHub, problem: &str) {
    let error = github.update(machine, false).unwrap_err();
    assert_eq!(error, problem, "{case}");
    machine.assert_only_the_old_program(case);
    assert!(machine.calls("systemctl").is_empty(), "{case}");
}

fn unchanged(problem: &str) -> String {
    format!("{problem}\nNothing was changed.")
}

#[test]
fn an_answer_of_github_that_is_not_a_release_is_an_error() {
    for (release, problem) in [
        (
            Ok((403, String::new())),
            "GitHub answered HTTP 403; try again later",
        ),
        (
            Err("no route"),
            "cannot reach GitHub: no route; try again later",
        ),
        (
            Ok((200, String::new())),
            "release cannot be read: EOF while parsing a value at line 1 column 0; try again later",
        ),
    ] {
        let mut github = GitHub::offering(next());
        github.release = release;
        assert_refused(problem, &Machine::downloaded(), &github, problem);
    }
}

#[test]
fn a_release_without_the_server_or_its_signature_is_refused_before_a_download() {
    let version = next();
    let name = format!("magic-island-server-{version}-linux-x64");
    let windows = format!("magic-island-{version}-win.exe");
    for (file, problem) in [
        (
            &windows,
            format!("{version} has no server for Linux; try again later"),
        ),
        (
            &name,
            format!("{version} is not signed, so it cannot be trusted; try again later"),
        ),
    ] {
        let github = GitHub::with_files(version, &[(file, PACKAGE_URL)]);
        let machine = Machine::downloaded();
        assert_refused(file, &machine, &github, &unchanged(&problem));
        assert_eq!(*github.asked.borrow(), [LATEST_RELEASE_URL]);
    }
}

#[test]
fn a_download_that_fails_or_does_not_match_the_signature_is_never_written_or_run() {
    let version = next();
    let mismatch = format!("the file of {version} does not match its signature; try again later");
    let failed = |reason: &str| format!("cannot download {version}: {reason}; try again later");
    let good = || GitHub::offering(version);
    let changed = NEW_PROGRAM.replace("magic", "Magic");
    let half = NEW_PROGRAM[..10].to_string();
    for (case, github, problem) in [
        (
            "no package",
            GitHub {
                package: Ok((404, String::new())),
                ..good()
            },
            failed("https://example.test/server answered HTTP 404"),
        ),
        (
            "connection lost",
            GitHub {
                package: Err("timed out"),
                ..good()
            },
            failed("timed out"),
        ),
        (
            "no signature",
            GitHub {
                signature: Ok((403, String::new())),
                ..good()
            },
            failed("https://example.test/server.minisig answered HTTP 403"),
        ),
        (
            "half a file",
            GitHub {
                package: Ok((200, half)),
                ..good()
            },
            mismatch.clone(),
        ),
        (
            "signature of another file",
            GitHub {
                package: Ok((200, changed)),
                ..good()
            },
            mismatch.clone(),
        ),
        (
            "not a signature",
            GitHub {
                signature: Ok((200, "<html>".to_string())),
                ..good()
            },
            mismatch.clone(),
        ),
        (
            "signed with another key",
            GitHub {
                key: RELEASE_PUBLIC_KEY,
                ..good()
            },
            mismatch,
        ),
    ] {
        let machine = Machine::installed(&["active"]);
        assert_refused(case, &machine, &github, &unchanged(&problem));
        assert!(machine.calls("timeout").is_empty(), "{case}");
    }
}

#[test]
fn a_new_program_that_does_not_name_the_offered_version_is_removed() {
    let version = next();
    let answered = |succeeded, output: &str, error: &str| Reply {
        succeeded,
        output: output.to_string(),
        error: error.to_string(),
    };
    for (case, version_reply, problem) in [
        (
            "hangs",
            answered(false, "", ""),
            format!("{version} does not work here: it does not answer"),
        ),
        (
            "needs a newer system",
            answered(false, "", "GLIBC_2.99 not found\n"),
            format!("{version} does not work here: GLIBC_2.99 not found"),
        ),
        (
            "an old signed file under a new name",
            answered(true, "magic-island-server 0.0.1\n", ""),
            format!(
                "the file of {version} is another version: magic-island-server 0.0.1; try again later"
            ),
        ),
    ] {
        let machine = Machine {
            version_reply,
            ..Machine::installed(&["active"])
        };
        let github = GitHub::offering(version);
        assert_refused(case, &machine, &github, &unchanged(&problem));
        let staged = machine.files().staged;
        assert_eq!(
            machine.calls("timeout"),
            [format!(
                "timeout --kill-after=1 10 {} --version",
                staged.display()
            )],
            "{case}"
        );
    }
}

#[test]
fn a_folder_that_cannot_be_written_keeps_the_old_program() {
    let staged = |files: ProgramFiles| files.staged;
    let previous = |files: ProgramFiles| files.previous;
    for blocked in [staged as fn(ProgramFiles) -> PathBuf, previous] {
        let machine = Machine::installed(&["active"]);
        let blocked = blocked(machine.files());
        fs::create_dir(&blocked).unwrap();
        let error = GitHub::offering(next())
            .update(&machine, false)
            .unwrap_err();
        let start = format!("cannot write {}: ", blocked.display());
        assert!(error.starts_with(&start), "{error}");
        assert!(error.ends_with("\nNothing was changed."), "{error}");
        machine.assert_only_the_old_program(&error);
        assert!(machine.calls("systemctl").is_empty());
    }
}

#[test]
fn sudo_is_refused_before_anything_is_asked() {
    let mut machine = Machine::installed(&["active"]);
    machine.fake.variables.insert("SUDO_USER", "ann".into());
    let github = GitHub::offering(next());
    let problem = "run it without sudo: magic-island-server update";
    assert_refused("sudo", &machine, &github, problem);
    assert!(github.asked.borrow().is_empty());
}

#[test]
fn a_second_update_at_the_same_time_says_so_and_asks_nothing() {
    let machine = Machine::downloaded();
    let first = claim_update(&machine.files().program).unwrap();
    let github = GitHub::offering(next());
    assert_refused(
        "second",
        &machine,
        &github,
        "another update is running; wait until it ends",
    );
    assert!(github.asked.borrow().is_empty());
    drop(first);
    github.update(&machine, false).unwrap();
    assert_eq!(machine.program(), NEW_PROGRAM);
}
