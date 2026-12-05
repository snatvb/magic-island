use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use magic_island_core::update::Version;

use super::swap::swap_command;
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

fn exited_pid() -> u32 {
    let mut child = Command::new("/usr/bin/true").spawn().expect("true");
    child.wait().expect("wait");
    child.id()
}

#[test]
fn the_helper_puts_the_new_bundle_in_place_of_the_old_one() {
    let scratch = Scratch::new("swap");
    let bundle = scratch.root.join("Magic Island.app");
    let staging = scratch.root.join(".magic-island-update-1");
    let new_app = staging.join("unpacked/Magic Island.app");
    fake_app(&bundle, "old", "0.1.0");
    fake_app(&new_app, "new", "0.2.0");
    let status = swap_command(
        exited_pid(),
        &bundle,
        &new_app,
        &staging,
        Path::new("/usr/bin/true"),
    )
    .status()
    .expect("helper runs");
    assert!(status.success());
    assert_eq!(
        fs::read_to_string(bundle.join("marker")).expect("marker"),
        "new"
    );
    assert!(!staging.exists());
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
