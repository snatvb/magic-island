use serde::Deserialize;

use super::{CheckError, Version};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub html_url: String,
    pub assets: Vec<Asset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Asset {
    pub name: String,
    #[serde(rename = "browser_download_url")]
    pub download_url: String,
}

#[derive(Deserialize)]
struct Wire {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

impl Wire {
    fn into_release(self) -> Option<Release> {
        let version = Version::parse(&self.tag_name)?;
        Some(Release {
            version,
            html_url: self.html_url,
            assets: self.assets,
        })
    }
}

pub fn parse_release(body: &[u8]) -> Result<Release, CheckError> {
    let wire: Wire = serde_json::from_slice(body).map_err(parse_error)?;
    let tag = wire.tag_name.clone();
    wire.into_release()
        .ok_or_else(|| CheckError::Parse(format!("tag is not vX.Y.Z: {tag}")))
}

pub fn parse_newest_release(body: &[u8]) -> Result<Option<Release>, CheckError> {
    let wires: Vec<Wire> = serde_json::from_slice(body).map_err(parse_error)?;
    Ok(wires
        .into_iter()
        .filter(|wire| !wire.draft)
        .filter_map(Wire::into_release)
        .max_by_key(|release| release.version))
}

fn parse_error(error: serde_json::Error) -> CheckError {
    CheckError::Parse(error.to_string())
}
