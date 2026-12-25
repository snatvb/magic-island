use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::{Asset, Release, UpdateFailure, Version};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    MacBundle,
    WindowsExe,
    LinuxServer,
}

impl PackageKind {
    pub fn file_name(self, version: Version) -> String {
        match self {
            PackageKind::MacBundle => format!("Magic-Island-{version}-mac.zip"),
            PackageKind::WindowsExe => format!("magic-island-{version}-win.exe"),
            PackageKind::LinuxServer => format!("magic-island-server-{version}-linux-x64"),
        }
    }
}

pub struct Package<'a> {
    pub asset: &'a Asset,
    pub signature: Option<&'a Asset>,
}

pub fn pick_package(release: &Release, kind: PackageKind) -> Option<Package<'_>> {
    let name = kind.file_name(release.version);
    let asset = release.assets.iter().find(|asset| asset.name == name)?;
    let signature_name = format!("{name}.minisig");
    let signature = release
        .assets
        .iter()
        .find(|asset| asset.name == signature_name);
    Some(Package { asset, signature })
}

pub fn bundle_root(executable: &Path) -> Option<&Path> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let in_macos = macos.file_name()? == "MacOS";
    let in_contents = contents.file_name()? == "Contents";
    let is_app = bundle.extension()? == "app";
    (in_macos && in_contents && is_app).then_some(bundle)
}

pub fn is_offered_version(plist_value: &str, offered: Version) -> bool {
    Version::parse(plist_value.trim()) == Some(offered)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallError {
    pub failure: UpdateFailure,
    pub reason: String,
}

impl InstallError {
    pub fn new(failure: UpdateFailure, reason: impl Into<String>) -> InstallError {
        InstallError {
            failure,
            reason: reason.into(),
        }
    }
}

pub struct ProgramSwap {
    pub running: PathBuf,
    pub staged: PathBuf,
    pub aside: PathBuf,
}

impl ProgramSwap {
    pub fn for_running(running: &Path) -> ProgramSwap {
        ProgramSwap {
            running: running.to_path_buf(),
            staged: running.with_file_name("magic-island.new.exe"),
            aside: running.with_file_name("magic-island.old.exe"),
        }
    }

    pub fn for_bundle(bundle: &Path, new_app: &Path, staging: &Path) -> ProgramSwap {
        ProgramSwap {
            running: bundle.to_path_buf(),
            staged: new_app.to_path_buf(),
            aside: staging.join("previous"),
        }
    }

    pub fn hand_over(
        &self,
        start_supervisor: &dyn Fn() -> io::Result<()>,
    ) -> Result<(), InstallError> {
        exchange(&self.running, &self.aside, &self.staged)
            .map_err(|reason| InstallError::new(UpdateFailure::Replace, reason))?;
        start_supervisor().map_err(|error| {
            let _ = self.put_back();
            InstallError::new(
                UpdateFailure::Other,
                format!("cannot start the installer: {error}"),
            )
        })
    }

    pub fn put_back(&self) -> Result<(), String> {
        if !self.aside.exists() {
            return Err(format!("{} is gone", self.aside.display()));
        }
        if self.running.exists() {
            exchange(&self.running, &self.staged, &self.aside)
        } else {
            move_to(&self.aside, &self.running)
        }
    }
}

fn exchange(place: &Path, parked: &Path, incoming: &Path) -> Result<(), String> {
    move_to(place, parked)?;
    move_to(incoming, place).inspect_err(|_| {
        let _ = fs::rename(parked, place);
    })
}

fn move_to(from: &Path, to: &Path) -> Result<(), String> {
    fs::rename(from, to).map_err(|error| format!("cannot move {}: {error}", from.display()))
}
