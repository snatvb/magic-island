use super::{Release, Version};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available(Release),
}

impl UpdateStatus {
    pub fn offered(&self) -> Option<&Release> {
        match self {
            UpdateStatus::UpToDate => None,
            UpdateStatus::Available(release) => Some(release),
        }
    }
}

pub fn judge(current: Version, latest: Option<Release>) -> UpdateStatus {
    match latest {
        Some(release) if release.version > current => UpdateStatus::Available(release),
        _ => UpdateStatus::UpToDate,
    }
}
