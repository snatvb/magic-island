use magic_island_core::update::{Asset, Release, UpdateStatus, Version};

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
fn the_island_window_keeps_its_open_width_while_the_update_button_grows() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_notch_gap(320.0);
    island.set_update_shown(true);
    island.set_update_enabled(true);
    island.set_update_label(SharedString::from("Update 0.2.0"));
    crate::test_platform::render_last_window(900, 300);
    let open_width = island.get_expanded_width();
    let resizes = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&resizes);
    island.on_expanded_size_changed(move || counter.set(counter.get() + 1));
    for step in 0..=40 {
        island.set_expansion(step as f32 / 40.0);
        crate::test_platform::render_last_window(900, 300);
        assert_eq!(island.get_expanded_width(), open_width, "step {step}");
    }
    assert!(open_width > 380.0, "{open_width}");
    assert_eq!(island.get_island_width(), open_width);
    assert_eq!(resizes.get(), 0);
}
