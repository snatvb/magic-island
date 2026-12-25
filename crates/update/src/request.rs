use std::time::Duration;

use super::{CheckError, Release, Version, parse_newest_release, parse_release};
use crate::UpdateChannel;

pub const LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/snatvb/magic-island/releases/latest";
pub const ALL_RELEASES_URL: &str =
    "https://api.github.com/repos/snatvb/magic-island/releases?per_page=30";
const RELEASE_BY_TAG_URL: &str = "https://api.github.com/repos/snatvb/magic-island/releases/tags/v";
pub const REQUEST_HEADERS: [(&str, &str); 2] = [
    ("User-Agent", "magic-island-update-check"),
    ("Accept", "application/vnd.github+json"),
];
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

const HTTP_OK: u16 = 200;
const HTTP_NOT_FOUND: u16 = 404;

pub struct HttpReply {
    pub status: u16,
    pub body: Vec<u8>,
}

pub fn require_https(url: &str) -> Result<(), String> {
    if url.starts_with("https://") {
        Ok(())
    } else {
        Err(format!("only https is allowed: {url}"))
    }
}

pub fn fetch_newest(
    channel: UpdateChannel,
    get: impl FnOnce(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>,
) -> Result<Option<Release>, CheckError> {
    match channel {
        UpdateChannel::Stable => fetch_latest(get),
        UpdateChannel::Prerelease => fetch_at(ALL_RELEASES_URL, get, parse_newest_release),
    }
}

pub fn fetch_latest(
    get: impl FnOnce(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>,
) -> Result<Option<Release>, CheckError> {
    fetch_at(LATEST_RELEASE_URL, get, |body| {
        parse_release(body).map(Some)
    })
}

pub fn fetch_version(
    version: Version,
    get: impl FnOnce(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>,
) -> Result<Option<Release>, CheckError> {
    let url = format!("{RELEASE_BY_TAG_URL}{version}");
    let found = fetch_at(&url, get, |body| parse_release(body).map(Some))?;
    Ok(found.filter(|release| release.version == version))
}

fn fetch_at(
    url: &str,
    get: impl FnOnce(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>,
    parse: fn(&[u8]) -> Result<Option<Release>, CheckError>,
) -> Result<Option<Release>, CheckError> {
    let reply = get(url, &REQUEST_HEADERS, REQUEST_TIMEOUT).map_err(CheckError::Transport)?;
    match reply.status {
        HTTP_OK => parse(&reply.body),
        HTTP_NOT_FOUND => Ok(None),
        status => Err(CheckError::Status(status)),
    }
}

pub const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
pub const DOWNLOAD_HEADERS: [(&str, &str); 1] = [("User-Agent", "magic-island-update-check")];

pub fn fetch_bytes(
    url: &str,
    get: impl FnOnce(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String>,
) -> Result<Vec<u8>, String> {
    let reply = get(url, &DOWNLOAD_HEADERS, DOWNLOAD_TIMEOUT)?;
    match reply.status {
        HTTP_OK => Ok(reply.body),
        status => Err(format!("{url} answered HTTP {status}")),
    }
}
