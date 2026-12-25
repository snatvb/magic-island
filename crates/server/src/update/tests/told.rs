use magic_island_platform::HOME_VAR;
use magic_island_update::{UpdateNote, installing};

use super::service::{RESTART, after_the_restart};
use super::*;

fn note(machine: &Machine) -> UpdateNote {
    update_note(&machine.fake)
}

fn at_step(version: Version, step: UpdateStep) -> UpdateProgress {
    UpdateProgress { version, step }
}

fn failed(version: Version, why: UpdateFailure) -> Option<UpdateProgress> {
    Some(at_step(version, UpdateStep::Failed(why)))
}

fn by_tag() -> String {
    format!("{RELEASES_BY_TAG}/v{}", next())
}

#[test]
fn a_named_version_is_installed_and_every_step_is_told() {
    let machine = after_the_restart(&[("active", 1)]);
    let github = GitHub::offering(next());
    let while_asking = RefCell::new(Vec::new());
    let get = |url: &str, headers: &[(&str, &str)], _: Duration| {
        while_asking.borrow_mut().push(note(&machine).read());
        github.reply(url, headers)
    };
    let source = ReleaseSource {
        get: &get,
        public_key: TEST_KEY,
    };
    let report = update_from(&source, &machine, Wanted::Exactly(next())).unwrap();
    assert_eq!(
        report.lines,
        [
            format!("updated from {PACKAGE_VERSION} to {}", next()),
            "service: running".to_string(),
        ]
    );
    let asked = github.asked.borrow();
    assert_eq!(*asked, [&by_tag(), PACKAGE_URL, SIGNATURE_URL]);
    let downloading = Some(at_step(next(), UpdateStep::Downloading));
    assert_eq!(*while_asking.borrow(), [downloading; 3]);
    assert_eq!(
        *machine.told_at_restarts.borrow(),
        [Some(installing(next()))]
    );
    assert_eq!(note(&machine).read(), None);
    assert_eq!(machine.program(), NEW_PROGRAM);
    machine.assert_no_leftovers("a named version");
}

#[test]
fn a_named_version_that_is_not_newer_is_not_even_asked_for() {
    let older = Version {
        major: 0,
        minor: 0,
        patch: 1,
    };
    for version in [older, current_version()] {
        let machine = Machine::installed(&["active"]);
        note(&machine)
            .write(at_step(version, UpdateStep::Downloading))
            .unwrap();
        let github = GitHub::offering(next());
        let report = github.update_to(&machine, version).unwrap();
        assert_eq!(
            report.lines,
            [format!(
                "{version} is not newer than {PACKAGE_VERSION}, so it was not installed"
            )]
        );
        assert!(!report.has_problems);
        assert!(github.asked.borrow().is_empty());
        assert!(machine.calls("restart").is_empty());
        assert_eq!(note(&machine).read(), None);
        machine.assert_only_the_old_program("not newer");
    }
}

#[test]
fn a_program_replaced_by_hand_with_the_named_version_gets_its_service_restarted() {
    let mut machine = Machine::installed(&["active"]);
    machine.fake.program_link = "/bin/magic-island-server (deleted)";
    let report = GitHub::offering(next())
        .update_to(&machine, current_version())
        .unwrap();
    assert_eq!(
        report.lines[1],
        format!("the service still ran an older version; now it runs {PACKAGE_VERSION}")
    );
    assert_eq!(machine.calls("restart"), [RESTART]);
}

#[test]
fn every_failure_before_the_swap_is_told_by_its_word() {
    let version = next();
    let good = || GitHub::offering(version);
    let name = format!("magic-island-server-{version}-linux-x64");
    let answers = |succeeded, output: &str| Reply {
        succeeded,
        output: output.to_string(),
        error: String::new(),
    };
    let good_answer = || answers(true, &format!("magic-island-server {version}"));
    let releasing = |release| GitHub { release, ..good() };
    let gone = || Ok((404, String::new()));
    let mut another_release = good();
    another_release.release = GitHub::offering(current_version()).release;
    for (github, version_reply, why, text) in [
        (
            releasing(gone()),
            good_answer(),
            UpdateFailure::NotPublished,
            "is not published",
        ),
        (
            another_release,
            good_answer(),
            UpdateFailure::NotPublished,
            "is not published",
        ),
        (
            releasing(Err("no route")),
            good_answer(),
            UpdateFailure::Download,
            "cannot reach GitHub: no route",
        ),
        (
            releasing(Ok((200, "{".to_string()))),
            good_answer(),
            UpdateFailure::Other,
            "release cannot be read",
        ),
        (
            GitHub::with_files(version, &[]),
            good_answer(),
            UpdateFailure::NoFile,
            "has no server for Linux",
        ),
        (
            GitHub::with_files(version, &[(&name, PACKAGE_URL)]),
            good_answer(),
            UpdateFailure::Signature,
            "is not signed",
        ),
        (
            GitHub {
                package: gone(),
                ..good()
            },
            good_answer(),
            UpdateFailure::Download,
            "cannot download",
        ),
        (
            GitHub {
                key: RELEASE_PUBLIC_KEY,
                ..good()
            },
            good_answer(),
            UpdateFailure::Signature,
            "does not match its signature",
        ),
        (
            good(),
            answers(false, ""),
            UpdateFailure::DidNotStart,
            "does not work here",
        ),
        (
            good(),
            answers(true, "magic-island-server 0.0.1"),
            UpdateFailure::Other,
            "is another version",
        ),
    ] {
        let machine = Machine {
            version_reply,
            ..Machine::installed(&["active"])
        };
        let error = github.update_to(&machine, version).unwrap_err();
        assert!(error.contains(text), "{text}: {error}");
        assert_eq!(note(&machine).read(), failed(version, why), "{text}");
        assert!(machine.calls("restart").is_empty(), "{text}");
        machine.assert_only_the_old_program(text);
    }
}

#[test]
fn a_program_that_cannot_be_replaced_is_told_so() {
    let machine = Machine::installed(&["active"]);
    fs::create_dir(machine.files().previous).unwrap();
    GitHub::offering(next())
        .update_to(&machine, next())
        .unwrap_err();
    assert_eq!(
        note(&machine).read(),
        failed(next(), UpdateFailure::Replace)
    );
}

#[test]
fn the_failure_is_told_before_the_old_version_starts_again() {
    let machine = after_the_restart(&[("active", 3), ("failed", 1), ("active", 1)]);
    GitHub::offering(next())
        .update_to(&machine, next())
        .unwrap_err();
    let did_not_start = failed(next(), UpdateFailure::DidNotStart);
    assert_eq!(
        *machine.told_at_restarts.borrow(),
        [Some(installing(next())), did_not_start]
    );
    assert_eq!(note(&machine).read(), did_not_start);
    machine.assert_only_the_old_program("went back");
}

#[test]
fn an_interrupted_update_that_does_not_work_is_told_for_the_version_that_was_asked_for() {
    for (asked, why) in [
        (current_version(), UpdateFailure::DidNotStart),
        (next(), UpdateFailure::Other),
    ] {
        let machine = Machine::installed(&["active", "active", "failed", "active"]);
        fs::write(&machine.fake.running, NEW_PROGRAM).unwrap();
        fs::write(machine.files().previous, OLD_PROGRAM).unwrap();
        let github = GitHub::offering(next());
        github.update_to(&machine, asked).unwrap_err();
        let told = machine.told_at_restarts.borrow();
        assert_eq!(told[1], failed(asked, why));
        assert_eq!(note(&machine).read(), failed(asked, why));
        assert!(github.asked.borrow().is_empty());
        machine.assert_only_the_old_program("went back");
    }
}

#[test]
fn without_a_running_service_the_previous_program_stays_and_the_failure_is_told() {
    for state in ["inactive", "surprise"] {
        let machine = Machine::installed(&[state]);
        GitHub::offering(next())
            .update_to(&machine, next())
            .unwrap();
        assert_eq!(machine.program(), NEW_PROGRAM, "{state}");
        let previous = fs::read_to_string(machine.files().previous).unwrap();
        assert_eq!(previous, OLD_PROGRAM, "{state}");
        let told = note(&machine).read();
        assert_eq!(told, failed(next(), UpdateFailure::Other), "{state}");
    }
}

#[test]
fn a_named_update_beside_another_one_is_told_as_failed() {
    let machine = Machine::installed(&["active"]);
    let _other = claim_update(&machine.files().program).unwrap();
    let error = GitHub::offering(next())
        .update_to(&machine, next())
        .unwrap_err();
    assert_eq!(error, "another update is running; wait until it ends");
    assert_eq!(note(&machine).read(), failed(next(), UpdateFailure::Other));
}

#[test]
fn a_note_that_cannot_be_written_does_not_stop_the_update() {
    let mut machine = after_the_restart(&[("active", 1)]);
    let no_folder = machine.fake.root.join("a file");
    fs::write(&no_folder, "").unwrap();
    for data_folder in ["LOCALAPPDATA", "XDG_DATA_HOME"] {
        let blocked = no_folder.clone().into_os_string();
        machine.fake.variables.insert(data_folder, blocked);
    }
    assert!(machine.fake.variables.contains_key(HOME_VAR));
    GitHub::offering(next())
        .update_to(&machine, next())
        .unwrap();
    assert_eq!(machine.program(), NEW_PROGRAM);
    machine.assert_no_leftovers("no note");
    let said = machine.fake.said.borrow();
    assert!(said[0].starts_with("other machines cannot see how this update goes: "));
}

#[test]
fn an_update_without_a_name_writes_no_note_and_removes_only_an_untrue_one() {
    let newest = next();
    let later = Version {
        major: newest.major + 1,
        ..newest
    };
    let none = None;
    for (before, after) in [
        (none, none),
        (Some(at_step(later, UpdateStep::Downloading)), none),
        (Some(installing(later)), none),
        (failed(current_version(), UpdateFailure::Download), none),
        (failed(newest, UpdateFailure::Download), none),
        (
            failed(later, UpdateFailure::Download),
            failed(later, UpdateFailure::Download),
        ),
    ] {
        let machine = after_the_restart(&[("active", 1)]);
        if let Some(before) = before {
            note(&machine).write(before).unwrap();
        }
        GitHub::offering(newest).update(&machine, false).unwrap();
        assert_eq!(note(&machine).read(), after, "{before:?}");
    }
    let machine = after_the_restart(&[("failed", 1)]);
    GitHub::offering(newest)
        .update(&machine, false)
        .unwrap_err();
    assert_eq!(note(&machine).read(), None);
}
