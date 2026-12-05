use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use magic_island_core::update::{PackageKind, Version, bundle_root, is_offered_version};

mod swap;
#[cfg(test)]
mod tests;

pub const PACKAGE_KIND: PackageKind = PackageKind::MacBundle;

const DITTO: &str = "/usr/bin/ditto";
const PLUTIL: &str = "/usr/bin/plutil";
const XATTR: &str = "/usr/bin/xattr";
const OPEN: &str = "/usr/bin/open";
const QUARANTINE: &str = "com.apple.quarantine";

pub fn install_supported() -> bool {
    current_bundle().is_some()
}

pub fn discard_leftover_update() {}

fn current_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundle_root(&exe).map(Path::to_path_buf)
}

pub fn install_package(package: &[u8], version: Version) -> Result<(), String> {
    let bundle = current_bundle().ok_or("the app is not running from an app bundle")?;
    let parent = bundle
        .parent()
        .ok_or_else(|| format!("cannot write {}", bundle.display()))?;
    let staging = parent.join(format!(".magic-island-update-{}", std::process::id()));
    fs::create_dir(&staging).map_err(|_| format!("cannot write {}", parent.display()))?;
    let outcome = stage_bundle(&staging, package, version)
        .and_then(|new_app| launch_swap(&bundle, &new_app, &staging));
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    outcome
}

fn stage_bundle(staging: &Path, package: &[u8], version: Version) -> Result<PathBuf, String> {
    let archive = staging.join(PACKAGE_KIND.file_name(version));
    fs::write(&archive, package).map_err(|error| format!("cannot save the package: {error}"))?;
    let unpacked = staging.join("unpacked");
    run(Command::new(DITTO)
        .arg("-x")
        .arg("-k")
        .arg(&archive)
        .arg(&unpacked))?;
    let app = single_app(&unpacked)?;
    check_version(&app, version)?;
    check_quarantine(&app)?;
    Ok(app)
}

fn single_app(dir: &Path) -> Result<PathBuf, String> {
    let entries = fs::read_dir(dir).map_err(|error| format!("cannot read the package: {error}"))?;
    let apps: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
        .collect();
    match apps.as_slice() {
        [app] => Ok(app.clone()),
        _ => Err("the package does not hold exactly one app bundle".to_string()),
    }
}

fn check_version(app: &Path, version: Version) -> Result<(), String> {
    let plist = app.join("Contents/Info.plist");
    let output = Command::new(PLUTIL)
        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
        .arg(&plist)
        .output()
        .map_err(|error| format!("plutil: {error}"))?;
    let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if is_offered_version(&value, version) {
        Ok(())
    } else {
        Err(format!("the package is version {value}, not {version}"))
    }
}

fn check_quarantine(app: &Path) -> Result<(), String> {
    let output = Command::new(XATTR)
        .args(["-p", QUARANTINE])
        .arg(app)
        .output()
        .map_err(|error| format!("xattr: {error}"))?;
    if output.status.success() {
        Err(format!("the new bundle has {QUARANTINE} set"))
    } else {
        Ok(())
    }
}

fn launch_swap(bundle: &Path, new_app: &Path, staging: &Path) -> Result<(), String> {
    swap::swap_command(
        std::process::id(),
        bundle,
        new_app,
        staging,
        Path::new(OPEN),
    )
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .spawn()
    .map(drop)
    .map_err(|error| format!("cannot start the installer: {error}"))
}

fn run(command: &mut Command) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let status = command
        .status()
        .map_err(|error| format!("{program}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} failed with {status}"))
    }
}
