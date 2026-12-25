use std::fs;
use std::path::{Path, PathBuf};

use magic_island_update::{ProgramSwap, UpdateHost, Version};

use super::swap::staging_of;
use super::*;

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(case: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!(
            "magic-island-install-{}-{case}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("scratch dir");
        Scratch { root }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn fake_app(dir: &Path, marker: &str, version: &str) {
    fs::create_dir_all(dir.join("Contents")).expect("contents");
    fs::write(dir.join("marker"), marker).expect("marker");
    let plist = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>\n<key>CFBundleShortVersionString</key>\n<string>{version}</string>\n</dict></plist>\n"
    );
    fs::write(dir.join("Contents/Info.plist"), plist).expect("plist");
}

const NOBODY: u32 = u32::MAX;

fn set_aside(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let bundle = scratch.root.join("Мой Island.app");
    let staging = scratch.root.join(format!("{STAGING_PREFIX}1"));
    let new_app = staging.join("unpacked/Magic Island.app");
    fake_app(&bundle, "old", "0.1.0");
    fake_app(&new_app, "new", "0.2.0");
    let swap = ProgramSwap::for_bundle(&bundle, &new_app, &staging);
    swap.hand_over(&|| Ok(())).expect("the bundles are swapped");
    (bundle, staging)
}

fn marker(bundle: &Path) -> String {
    fs::read_to_string(bundle.join("marker")).expect("marker")
}

#[test]
fn the_old_bundle_comes_back_from_the_staging_folder() {
    let scratch = Scratch::new("back");
    let (bundle, staging) = set_aside(&scratch);
    assert_eq!(marker(&bundle), "new");
    let mut handover = UpdateHandover::in_staging(NOBODY, &bundle, &staging, String::new());
    handover
        .put_old_program_back()
        .expect("the old bundle is back");
    assert_eq!(marker(&bundle), "old");
    assert!(!staging.exists());
}

#[test]
fn the_new_bundle_is_watched_as_long_as_its_opener_lives() {
    let scratch = Scratch::new("watch");
    let (bundle, staging) = set_aside(&scratch);
    let handover = |opener: &str| {
        UpdateHandover::in_staging(NOBODY, &bundle, &staging, String::new()).opened_by(opener)
    };
    assert!(handover("/usr/bin/nothing-here").start_program().is_err());
    let mut waiting = handover("/usr/bin/yes");
    waiting.start_program().expect("the opener starts");
    assert!(waiting.program_is_running());
    waiting.stop_watching();
    assert!(!waiting.program_is_running());
}

#[test]
fn the_old_app_is_the_parent_of_the_supervisor() {
    let scratch = Scratch::new("parent");
    let parent = std::os::unix::process::parent_id();
    for (old_app, is_gone) in [(parent, false), (NOBODY, true)] {
        let mut handover =
            UpdateHandover::in_staging(old_app, &scratch.root, &scratch.root, String::new());
        assert_eq!(handover.old_app_is_gone(), is_gone);
    }
}

#[test]
fn the_supervisor_finds_the_staging_folder_from_its_own_place() {
    let cases = [
        (
            "/Apps/.s-1/previous/Contents/MacOS/magic-island",
            Some("/Apps/.s-1"),
        ),
        ("/Apps/Magic Island.app/Contents/MacOS/magic-island", None),
        ("/magic-island", None),
    ];
    for (supervisor, staging) in cases {
        assert_eq!(staging_of(Path::new(supervisor)), staging.map(Path::new));
    }
}

#[test]
fn only_staging_folders_are_swept() {
    let scratch = Scratch::new("sweep");
    let (bundle, staging) = set_aside(&scratch);
    assert!(discard_stagings(&scratch.root));
    assert!(!staging.exists());
    assert_eq!(marker(&bundle), "new");
    assert!(discard_stagings(&scratch.root));
}

#[test]
fn a_package_of_another_version_is_refused_before_the_swap() {
    let scratch = Scratch::new("version");
    fake_app(&scratch.root.join("Magic Island.app"), "new", "0.1.9");
    let version = Version {
        major: 0,
        minor: 2,
        patch: 0,
    };
    let result = check_version(&scratch.root.join("Magic Island.app"), version);
    assert_eq!(
        result,
        Err("the package is version 0.1.9, not 0.2.0".to_string())
    );
}

#[test]
fn a_package_of_the_offered_version_passes_the_version_check() {
    let scratch = Scratch::new("version-ok");
    fake_app(&scratch.root.join("Magic Island.app"), "new", "0.2.0");
    let version = Version {
        major: 0,
        minor: 2,
        patch: 0,
    };
    assert!(check_version(&scratch.root.join("Magic Island.app"), version).is_ok());
}
