use magic_island_core::update::{Release, fetch_bytes, pick_package, verify_release_package};

use crate::platform;

pub const SIGNATURE_FAILED: &str = "signature check failed";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Downloading,
    Verifying,
    Installing,
}

impl Step {
    pub fn label(self) -> &'static str {
        match self {
            Step::Downloading => "Downloading…",
            Step::Verifying => "Verifying…",
            Step::Installing => "Installing…",
        }
    }
}

pub fn install_release(release: &Release, report: &dyn Fn(Step)) -> Result<(), String> {
    let package = pick_package(release, platform::PACKAGE_KIND)
        .ok_or("the release has no file for this platform")?;
    report(Step::Downloading);
    let bytes = download(&package.asset.download_url)?;
    let signature_asset = package.signature.ok_or(SIGNATURE_FAILED)?;
    let signature = download(&signature_asset.download_url)?;
    report(Step::Verifying);
    verify_signature(&bytes, &signature)?;
    report(Step::Installing);
    platform::install_package(&bytes, release.version)
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    fetch_bytes(url, platform::http_get).map_err(|error| format!("download failed: {error}"))
}

fn verify_signature(package: &[u8], signature: &[u8]) -> Result<(), String> {
    let text = std::str::from_utf8(signature).map_err(|_| SIGNATURE_FAILED.to_string())?;
    verify_release_package(package, text).map_err(|error| {
        log_line!("update signature rejected: {error}");
        SIGNATURE_FAILED.to_string()
    })
}
