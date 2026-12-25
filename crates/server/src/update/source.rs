use std::time::Duration;

use magic_island_update::{
    CheckError, HttpReply, PackageKind, Release, UpdateChannel, UpdateFailure, Version,
    fetch_bytes, fetch_newest, fetch_version, pick_package, verify_with,
};

use super::failed::Failed;

type Get<'a> = &'a dyn Fn(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>;

pub struct ReleaseSource<'a> {
    pub get: Get<'a>,
    pub public_key: &'a str,
}

impl ReleaseSource<'_> {
    pub fn newest(&self, channel: UpdateChannel) -> Result<Option<Release>, Failed> {
        fetch_newest(channel, self.get).map_err(|error| cannot_ask(&error))
    }

    pub fn published(&self, version: Version) -> Result<Release, Failed> {
        fetch_version(version, self.get)
            .map_err(|error| cannot_ask(&error))?
            .ok_or_else(|| {
                Failed::new(
                    UpdateFailure::NotPublished,
                    format!("{version} is not published"),
                )
            })
    }

    pub fn signed_package(&self, release: &Release) -> Result<Vec<u8>, Failed> {
        let version = release.version;
        let package = pick_package(release, PackageKind::LinuxServer).ok_or_else(|| {
            Failed::new(
                UpdateFailure::NoFile,
                format!("{version} has no server for Linux; try again later"),
            )
        })?;
        let wrong_signature = |text| Failed::new(UpdateFailure::Signature, text);
        let signature = package.signature.ok_or_else(|| {
            wrong_signature(format!(
                "{version} is not signed, so it cannot be trusted; try again later"
            ))
        })?;
        let download = |url: &str| {
            fetch_bytes(url, self.get).map_err(|error| {
                Failed::new(
                    UpdateFailure::Download,
                    format!("cannot download {version}: {error}; try again later"),
                )
            })
        };
        let bytes = download(&package.asset.download_url)?;
        let signature = download(&signature.download_url)?;
        verify_with(
            self.public_key,
            &bytes,
            &String::from_utf8_lossy(&signature),
        )
        .map_err(|_| {
            wrong_signature(format!(
                "the file of {version} does not match its signature; try again later"
            ))
        })?;
        Ok(bytes)
    }
}

fn cannot_ask(error: &CheckError) -> Failed {
    let why = match error {
        CheckError::Transport(_) | CheckError::Status(_) => UpdateFailure::Download,
        CheckError::Parse(_) => UpdateFailure::Other,
    };
    Failed::new(why, format!("{error}; try again later"))
}
