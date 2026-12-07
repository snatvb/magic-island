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

#[test]
fn the_island_button_offers_the_version_and_shows_install_progress() {
    let cases = [
        (UpdateView::Unknown, InstallState::Idle, None),
        (UpdateView::UpToDate, InstallState::Idle, None),
        (
            UpdateView::Available("0.2.0".to_string()),
            InstallState::Idle,
            Some("Update 0.2.0"),
        ),
        (
            UpdateView::Available("0.2.0".to_string()),
            InstallState::Working(Step::Verifying),
            Some("Verifying…"),
        ),
        (
            UpdateView::Available("0.2.0".to_string()),
            InstallState::Failed(SIGNATURE_FAILED.to_string()),
            Some("Update 0.2.0"),
        ),
    ];
    for (view, install, expected) in cases {
        assert_eq!(
            island_label(&view, &install).as_deref(),
            expected,
            "{view:?} {install:?}"
        );
    }
}

#[test]
fn the_island_window_keeps_its_open_width_while_the_update_button_grows() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_notch_gap(320.0);
    island.set_update_shown(true);
    island.set_update_label(SharedString::from("Update 0.2.0"));
    let mut open_widths = Vec::new();
    for expansion in [0.0, 0.5, 1.0] {
        island.set_expansion(expansion);
        crate::test_platform::render_last_window(900, 300);
        open_widths.push(island.get_expanded_width());
    }
    assert!(open_widths[0] > 380.0, "{open_widths:?}");
    assert_eq!(open_widths, vec![open_widths[0]; 3]);
    assert_eq!(island.get_island_width(), open_widths[0]);
}
