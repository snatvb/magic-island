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
    assets: Vec<Asset>,
}

pub fn parse_release(body: &[u8]) -> Result<Release, CheckError> {
    let wire: Wire =
        serde_json::from_slice(body).map_err(|error| CheckError::Parse(error.to_string()))?;
    let version = Version::parse(&wire.tag_name)
        .ok_or_else(|| CheckError::Parse(format!("tag is not vX.Y.Z: {}", wire.tag_name)))?;
    Ok(Release {
        version,
        html_url: wire.html_url,
        assets: wire.assets,
    })
}
