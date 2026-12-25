use std::time::Duration;

use std::path::Path;

use super::*;
use crate::note::tests::Folder;

fn asset(name: &str) -> Asset {
    Asset {
        name: name.to_string(),
        download_url: format!("https://example.test/{name}"),
    }
}

fn release_with(names: &[&str]) -> Release {
    Release {
        version: Version {
            major: 0,
            minor: 2,
            patch: 0,
        },
        html_url: "https://example.test/release".to_string(),
        assets: names.iter().map(|name| asset(name)).collect(),
    }
}

const VERSION: Version = Version {
    major: 0,
    minor: 2,
    patch: 0,
};

#[test]
fn the_package_is_picked_by_platform_and_a_missing_one_is_none() {
    let mac = "Magic-Island-0.2.0-mac.zip";
    let win = "magic-island-0.2.0-win.exe";
    let release = release_with(&[mac, win, "Magic-Island-0.2.0-mac-dSYM.zip"]);
    let cases = [
        (PackageKind::MacBundle, Some(mac)),
        (PackageKind::WindowsExe, Some(win)),
    ];
    for (kind, expected) in cases {
        let picked = pick_package(&release, kind).map(|package| package.asset.name.as_str());
        assert_eq!(picked, expected);
    }
    let win_only = release_with(&[win]);
    assert!(pick_package(&win_only, PackageKind::MacBundle).is_none());
}

#[test]
fn a_package_without_its_minisig_has_no_signature() {
    let win = "magic-island-0.2.0-win.exe";
    let unsigned = release_with(&[win]);
    let package = pick_package(&unsigned, PackageKind::WindowsExe).expect("the exe is there");
    assert!(package.signature.is_none());
    let signed = release_with(&[win, "magic-island-0.2.0-win.exe.minisig"]);
    let package = pick_package(&signed, PackageKind::WindowsExe).expect("the exe is there");
    assert_eq!(
        package.signature.map(|asset| asset.name.as_str()),
        Some("magic-island-0.2.0-win.exe.minisig")
    );
}

#[test]
fn the_linux_server_is_picked_with_its_signature() {
    let server = "magic-island-server-0.2.0-linux-x64";
    let release = release_with(&[
        "magic-island-0.2.0-win.exe",
        server,
        "magic-island-server-0.2.0-linux-x64.minisig",
    ]);
    let package = pick_package(&release, PackageKind::LinuxServer).expect("the server is there");
    assert_eq!(package.asset.name, server);
    assert_eq!(
        package.signature.map(|asset| asset.name.as_str()),
        Some("magic-island-server-0.2.0-linux-x64.minisig")
    );
}

#[test]
fn the_bundle_root_is_the_app_above_the_executable() {
    let cases = [
        (
            "/Applications/Magic Island.app/Contents/MacOS/magic-island",
            Some("/Applications/Magic Island.app"),
        ),
        ("/work/target/release/magic-island", None),
        ("/opt/Magic Island/Contents/MacOS/magic-island", None),
        ("/Applications/Magic Island.app/magic-island", None),
        (
            "/Applications/Magic Island.app/Resources/Contents/magic-island",
            None,
        ),
    ];
    for (executable, expected) in cases {
        assert_eq!(bundle_root(Path::new(executable)), expected.map(Path::new));
    }
}

#[test]
fn the_offered_version_must_match_the_bundle_plist() {
    assert!(is_offered_version("0.2.0\n", VERSION));
    assert!(!is_offered_version("0.2", VERSION));
    assert!(!is_offered_version("0.1.9", VERSION));
}

#[test]
fn the_exe_swap_moves_the_running_exe_aside_then_the_staged_one_in() {
    let swap = ProgramSwap::for_running(Path::new("apps/magic-island.exe"));
    assert_eq!(swap.staged, Path::new("apps/magic-island.new.exe"));
    assert_eq!(swap.aside, Path::new("apps/magic-island.old.exe"));
    let folder = Folder::new("swap-order");
    let swap = swap_in(&folder);
    swap.hand_over(&|| Ok(())).unwrap();
    assert_eq!(contents(&swap), [Some("new"), None, Some("old")]);
}

#[test]
fn a_download_is_kept_only_when_the_answer_is_ok() {
    let ok = |_: &str, _: &[(&str, &str)], _: Duration| -> Result<HttpReply, String> {
        Ok(HttpReply {
            status: 200,
            body: b"exe".to_vec(),
        })
    };
    assert_eq!(
        fetch_bytes("https://example.test/a", ok),
        Ok(b"exe".to_vec())
    );
    let not_found = |_: &str, _: &[(&str, &str)], _: Duration| -> Result<HttpReply, String> {
        Ok(HttpReply {
            status: 404,
            body: Vec::new(),
        })
    };
    assert!(fetch_bytes("https://example.test/a", not_found).is_err());
    let broken = |_: &str, _: &[(&str, &str)], _: Duration| -> Result<HttpReply, String> {
        Err("offline".to_string())
    };
    assert!(fetch_bytes("https://example.test/a", broken).is_err());
}

fn swap_in(folder: &Folder) -> ProgramSwap {
    let bundle = folder.path().join("Мой остров 1");
    let staging = folder.path().join("staging");
    std::fs::create_dir(&staging).unwrap();
    let swap = ProgramSwap::for_bundle(&bundle, &staging.join("new"), &staging);
    for (place, text) in [(&swap.running, "old"), (&swap.staged, "new")] {
        std::fs::create_dir(place).unwrap();
        std::fs::write(place.join("program"), text).unwrap();
    }
    swap
}

fn contents(swap: &ProgramSwap) -> [Option<&'static str>; 3] {
    [&swap.running, &swap.staged, &swap.aside].map(|place| {
        let text = std::fs::read_to_string(place.join("program")).ok()?;
        ["old", "new"].into_iter().find(|known| *known == text)
    })
}

#[test]
fn a_supervisor_that_cannot_start_puts_the_old_program_back() {
    let folder = Folder::new("swap-supervisor");
    let swap = swap_in(&folder);
    let error = swap
        .hand_over(&|| Err(std::io::Error::other("refused")))
        .unwrap_err();
    assert_eq!(error.failure, UpdateFailure::Other);
    assert_eq!(contents(&swap), [Some("old"), Some("new"), None]);
}

#[test]
fn a_new_program_that_cannot_be_moved_leaves_the_old_one_in_place() {
    let folder = Folder::new("swap-half");
    let swap = swap_in(&folder);
    std::fs::remove_dir_all(&swap.staged).unwrap();
    let error = swap.hand_over(&|| panic!("nothing to finish")).unwrap_err();
    assert_eq!(error.failure, UpdateFailure::Replace);
    assert_eq!(contents(&swap), [Some("old"), None, None]);
}

#[test]
fn the_old_program_comes_back_also_when_the_new_one_vanished_and_only_once() {
    for vanishes in [false, true] {
        let folder = Folder::new("swap-back");
        let swap = swap_in(&folder);
        swap.hand_over(&|| Ok(())).unwrap();
        if vanishes {
            std::fs::remove_dir_all(&swap.running).unwrap();
        }
        let parked = (!vanishes).then_some("new");
        swap.put_back().unwrap();
        assert_eq!(contents(&swap), [Some("old"), parked, None]);
        assert!(swap.put_back().is_err());
        assert_eq!(contents(&swap), [Some("old"), parked, None]);
    }
}
