use magic_island_update::{Asset, CheckError, Release, UpdateStatus, Version};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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
