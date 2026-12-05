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
