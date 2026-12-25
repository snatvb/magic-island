use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use magic_island_update::{
    InstallError, PackageKind, ProgramSwap, UpdateFailure, Version, bundle_root,
    is_offered_version, supervisor_command, write_whole_file,
};

mod swap;
#[cfg(test)]
mod tests;

pub use swap::UpdateHandover;

pub const PACKAGE_KIND: PackageKind = PackageKind::MacBundle;

const DITTO: &str = "/usr/bin/ditto";
const PLUTIL: &str = "/usr/bin/plutil";
const XATTR: &str = "/usr/bin/xattr";
const STAGING_PREFIX: &str = ".magic-island-update-";
const QUARANTINE: &str = "com.apple.quarantine";

pub fn install_supported() -> bool {
    current_bundle().is_some()
}

pub fn discard_leftover_update() -> bool {
    let bundle = current_bundle();
    let Some(folder) = bundle.as_deref().and_then(Path::parent) else {
        return true;
    };
    discard_stagings(folder)
}

fn discard_stagings(folder: &Path) -> bool {
    let Ok(entries) = fs::read_dir(folder) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            name.to_string_lossy().starts_with(STAGING_PREFIX)
        })
        .all(|entry| fs::remove_dir_all(entry.path()).is_ok())
}

fn current_bundle() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundle_root(&exe).map(Path::to_path_buf)
}

pub fn install_package(package: &[u8], version: Version) -> Result<(), InstallError> {
    let other = |reason| InstallError::new(UpdateFailure::Other, reason);
    let cannot_write = |place: &Path| {
        InstallError::new(
            UpdateFailure::Replace,
            format!("cannot write {}", place.display()),
        )
    };
    let bundle = current_bundle()
        .ok_or_else(|| other("the app is not running from an app bundle".to_string()))?;
    let parent = bundle.parent().ok_or_else(|| cannot_write(&bundle))?;
    let staging = parent.join(format!("{STAGING_PREFIX}{}", std::process::id()));
    fs::create_dir(&staging).map_err(|_| cannot_write(parent))?;
    let outcome = stage_bundle(&staging, package, version)
        .map_err(other)
        .and_then(|new_app| launch_supervisor(&bundle, &new_app, &staging, version));
    if outcome.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    outcome
}

fn stage_bundle(staging: &Path, package: &[u8], version: Version) -> Result<PathBuf, String> {
    let archive = staging.join(PACKAGE_KIND.file_name(version));
    write_whole_file(&archive, package)
        .map_err(|error| format!("cannot save the package: {error}"))?;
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

fn launch_supervisor(
    bundle: &Path,
    new_app: &Path,
    staging: &Path,
    version: Version,
) -> Result<(), InstallError> {
    let swap = ProgramSwap::for_bundle(bundle, new_app, staging);
    swap.hand_over(&|| {
        let program = std::env::current_exe()?;
        let program = program
            .strip_prefix(bundle)
            .map_err(std::io::Error::other)?;
        // When a job of launchd ends, launchd kills what is left of its process group.
        supervisor_command(&swap.aside.join(program), bundle, version)
            .process_group(0)
            .spawn()
            .map(drop)
    })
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
