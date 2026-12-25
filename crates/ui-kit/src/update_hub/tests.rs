use magic_island_update::{
    Asset, CheckError, Release, UpdateFailure, UpdateStatus, Version, installing,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::install::tests::Folder;
use super::install::{SIGNATURE_FAILED, Step};
use super::*;

fn release(version: Version) -> Release {
    Release {
        version,
        html_url: "https://github.com/snatvb/magic-island/releases/tag/v0.2.0".to_string(),
        assets: Vec::<Asset>::new(),
    }
}

#[test]
fn the_about_page_says_nothing_before_a_check_and_names_the_offered_version() {
    let newer = Version {
        major: 0,
        minor: 2,
        patch: 0,
    };
    let cases = [
        (None, UpdateView::Unknown),
        (Some(UpdateStatus::UpToDate), UpdateView::UpToDate),
        (
            Some(UpdateStatus::Available(release(newer))),
            UpdateView::Available("0.2.0".to_string()),
        ),
    ];
    for (status, expected) in cases {
        assert_eq!(update_view(status.as_ref()), expected);
    }
}

#[test]
fn the_check_link_waits_while_checking_and_names_the_last_failure() {
    let cases = [
        (false, None, "Check for updates", true, ""),
        (true, None, "Checking…", false, ""),
        (
            false,
            Some("GitHub answered HTTP 503"),
            "Check for updates",
            true,
            "Check failed: GitHub answered HTTP 503",
        ),
        (
            true,
            Some("GitHub answered HTTP 503"),
            "Checking…",
            false,
            "",
        ),
    ];
    for (checking, error, label, enabled, shown_error) in cases {
        assert_eq!(
            check_view(checking, error),
            CheckView {
                label,
                enabled,
                error: shown_error.to_string(),
            }
        );
    }
}

#[test]
fn the_install_button_reads_idle_working_failed_and_non_release_builds() {
    let cases = [
        (InstallState::Idle, true, "Install and restart", true, ""),
        (
            InstallState::Working(Step::Downloading),
            true,
            "Downloading…",
            false,
            "",
        ),
        (
            InstallState::Working(Step::Verifying),
            true,
            "Verifying…",
            false,
            "",
        ),
        (
            InstallState::Working(Step::Installing),
            true,
            "Installing…",
            false,
            "",
        ),
        (
            InstallState::Failed(SIGNATURE_FAILED.to_string()),
            true,
            "Install and restart",
            true,
            "Update failed: signature check failed",
        ),
        (
            InstallState::Idle,
            false,
            "Install from a release build",
            false,
            "",
        ),
    ];
    for (install, installable, label, enabled, error) in cases {
        assert_eq!(
            install_view(&install, installable),
            InstallView {
                label: label.to_string(),
                enabled,
                error: error.to_string(),
            }
        );
    }
}

#[test]
fn the_island_button_offers_the_version_and_shows_install_progress() {
    let offered = || UpdateView::Available("0.2.0".to_string());
    let cases = [
        (UpdateView::Unknown, InstallState::Idle, true, None),
        (UpdateView::UpToDate, InstallState::Idle, true, None),
        (
            offered(),
            InstallState::Idle,
            true,
            Some(("Update 0.2.0", true)),
        ),
        (
            offered(),
            InstallState::Working(Step::Verifying),
            true,
            Some(("Verifying…", false)),
        ),
        (
            offered(),
            InstallState::Failed(SIGNATURE_FAILED.to_string()),
            true,
            Some(("Update 0.2.0", true)),
        ),
        (
            offered(),
            InstallState::Idle,
            false,
            Some(("Install from a release build", false)),
        ),
    ];
    for (view, install, installable, expected) in cases {
        let button = island_button(&view, &install, installable);
        let shown = button
            .as_ref()
            .map(|button| (button.label.as_str(), button.enabled));
        assert_eq!(shown, expected, "{view:?} {install:?} {installable}");
    }
}

#[test]
fn a_new_subscriber_drops_the_listeners_of_closed_windows() {
    let hub = UpdateHub::new();
    let closed = Arc::new(AtomicBool::new(false));
    let window_closed = Arc::clone(&closed);
    hub.subscribe(move |_| !window_closed.load(Ordering::SeqCst));
    closed.store(true, Ordering::SeqCst);
    hub.subscribe(|_| true);
    assert_eq!(lock_state(&hub.shared).listeners.len(), 1);
}

#[test]
fn install_steps_never_reach_the_windows_from_the_install_thread() {
    let hub = UpdateHub::new();
    let callers = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&callers);
    hub.subscribe(move |_| {
        seen.lock().unwrap().push(std::thread::current().id());
        true
    });
    let shared = Arc::clone(&hub.shared);
    let worker = std::thread::spawn(move || {
        report_step(&shared, Step::Verifying);
        std::thread::current().id()
    });
    let worker = worker.join().unwrap();
    assert!(!callers.lock().unwrap().contains(&worker));
}

#[test]
fn a_good_check_after_a_failed_one_clears_the_error() {
    let hub = UpdateHub::new();
    finish(&hub.shared, Err(CheckError::Status(503)));
    assert_eq!(
        hub_view(&lock_state(&hub.shared)).check.error,
        "Check failed: GitHub answered HTTP 503"
    );
    finish(&hub.shared, Ok(None));
    assert_eq!(hub_view(&lock_state(&hub.shared)).check.error, "");
}

#[test]
fn start_install_does_nothing_while_an_install_runs() {
    let hub = UpdateHub::new();
    {
        let mut state = lock_state(&hub.shared);
        state.installable = true;
        state.status = Some(UpdateStatus::Available(release(Version {
            major: 0,
            minor: 2,
            patch: 0,
        })));
        state.install = InstallState::Working(Step::Verifying);
    }
    hub.start_install();
    assert_eq!(
        lock_state(&hub.shared).install,
        InstallState::Working(Step::Verifying)
    );
}

fn next_version() -> Version {
    let running = current_version();
    Version {
        patch: running.patch + 1,
        ..running
    }
}

fn view_of(hub: &UpdateHub) -> HubView {
    hub_view(&lock_state(&hub.shared))
}

#[test]
fn the_version_that_came_back_tells_why_and_offers_another_try() {
    let folder = Folder::new("came-back");
    let told = UpdateProgress {
        version: next_version(),
        step: UpdateStep::Failed(UpdateFailure::DidNotStart),
    };
    let note = UpdateNote::in_file(Some(folder.note_file()));
    note.write(told).unwrap();
    let hub = UpdateHub::new().with_note(Some(folder.note_file()));
    lock_state(&hub.shared).installable = true;
    let view = view_of(&hub);
    let (next, running) = (next_version(), current_version());
    assert_eq!(
        view.install.error,
        format!("Update failed: {next} did not start, {running} is back")
    );
    assert!(view.install.enabled);
    assert_eq!(view.progress, Some(told));
}

#[test]
fn a_note_that_tells_no_failure_shows_nothing() {
    let folder = Folder::new("nothing-told");
    let note = UpdateNote::in_file(Some(folder.note_file()));
    let outdated = UpdateProgress {
        version: current_version(),
        step: UpdateStep::Failed(UpdateFailure::DidNotStart),
    };
    for told in [outdated, installing(next_version())] {
        note.write(told).unwrap();
        let hub = UpdateHub::new().with_note(Some(folder.note_file()));
        let view = view_of(&hub);
        assert_eq!((view.install.error.as_str(), view.progress), ("", None));
    }
}

#[test]
fn a_normal_quit_proves_the_new_version_at_once() {
    let folder = Folder::new("quits");
    let note = UpdateNote::in_file(Some(folder.note_file()));
    note.write(installing(current_version())).unwrap();
    let hub = UpdateHub::new().with_note(Some(folder.note_file()));
    assert!(note.read().is_some(), "the start alone proves nothing");
    hub.quits_normally();
    assert_eq!(note.read(), None);
}

#[test]
fn an_install_tells_its_progress_to_other_machines() {
    let hub = UpdateHub::new();
    let mut state = lock_state(&hub.shared);
    assert!(!hub_is_begun(&mut state), "a debug build installs nothing");
    state.installable = true;
    assert!(hub_is_begun(&mut state));
    assert!(!hub_is_begun(&mut state), "one install at a time");
    let steps = [
        (Step::Downloading, UpdateStep::Downloading),
        (Step::Verifying, UpdateStep::Installing),
        (Step::Installing, UpdateStep::Installing),
    ];
    for (step, told) in steps {
        set_step(&mut state, step);
        let progress = hub_view(&state).progress.unwrap();
        assert_eq!((progress.version, progress.step), (next_version(), told));
    }
    drop(state);
    let refused = InstallError::new(UpdateFailure::Signature, SIGNATURE_FAILED);
    finish_install(&hub.shared, Err(refused));
    let view = view_of(&hub);
    let told = view.progress.map(|progress| progress.step);
    assert_eq!(told, Some(UpdateStep::Failed(UpdateFailure::Signature)));
    assert_eq!(view.install.error, "Update failed: signature check failed");
    assert!(
        hub_is_begun(&mut lock_state(&hub.shared)),
        "it can be tried again"
    );
}

fn hub_is_begun(state: &mut HubState) -> bool {
    begins_install(state, next_version())
}

#[test]
fn a_version_is_installed_only_when_it_is_newer_and_can_be_installed() {
    let running = current_version();
    let older = Version {
        major: 0,
        minor: 0,
        patch: 1,
    };
    let cases = [(true, running), (true, older), (false, next_version())];
    for (installable, version) in cases {
        let hub = UpdateHub::new();
        lock_state(&hub.shared).installable = installable;
        assert_eq!(hub.can_install(), installable);
        hub.install_version(version);
        assert_eq!(view_of(&hub).progress, None, "{version}");
    }
}

#[test]
fn the_newest_version_is_the_offered_one_or_the_running_one() {
    let hub = UpdateHub::new();
    assert_eq!(hub.newest(), current_version());
    finish(&hub.shared, Ok(Some(release(next_version()))));
    assert_eq!(hub.newest(), next_version());
}

#[test]
fn nothing_is_swept_while_an_install_works() {
    let hub = UpdateHub::new();
    let sweeps = std::cell::Cell::new(0);
    let sweep = || {
        sweeps.set(sweeps.get() + 1);
        true
    };
    let mut state = lock_state(&hub.shared);
    state.install = InstallState::Working(Step::Installing);
    settle(&mut state, Instant::now(), &sweep);
    assert_eq!(sweeps.get(), 0);
    state.install = InstallState::Idle;
    settle(&mut state, Instant::now(), &sweep);
    assert_eq!(sweeps.get(), 1);
}
