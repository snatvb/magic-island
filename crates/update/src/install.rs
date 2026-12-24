use std::path::{Path, PathBuf};

use super::{Asset, Release, Version};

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

pub struct ExeSwap {
    pub running: PathBuf,
    pub staged: PathBuf,
    pub aside: PathBuf,
}

impl ExeSwap {
    pub fn for_running(running: &Path) -> ExeSwap {
        ExeSwap {
            running: running.to_path_buf(),
            staged: running.with_file_name("magic-island.new.exe"),
            aside: running.with_file_name("magic-island.old.exe"),
        }
    }

    pub fn renames(&self) -> [(&Path, &Path); 2] {
        [
            (self.running.as_path(), self.aside.as_path()),
            (self.staged.as_path(), self.running.as_path()),
        ]
    }
}
