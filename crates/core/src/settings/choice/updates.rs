use std::time::Duration;

use super::Choice;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UpdateCheck {
    Off,
    Hour,
    #[default]
    ThreeHours,
    SixHours,
    Day,
}

impl Choice for UpdateCheck {
    const ALL: &'static [Self] = &[
        UpdateCheck::Off,
        UpdateCheck::Hour,
        UpdateCheck::ThreeHours,
        UpdateCheck::SixHours,
        UpdateCheck::Day,
    ];
    const LABELS: &'static [&'static str] = &["Off", "1 h", "3 h", "6 h", "24 h"];

    fn word(self) -> &'static str {
        match self {
            UpdateCheck::Off => "off",
            UpdateCheck::Hour => "1h",
            UpdateCheck::ThreeHours => "3h",
            UpdateCheck::SixHours => "6h",
            UpdateCheck::Day => "24h",
        }
    }
}

impl UpdateCheck {
    pub fn every(self) -> Option<Duration> {
        match self {
            UpdateCheck::Off => None,
            UpdateCheck::Hour => Some(Duration::from_secs(60 * 60)),
            UpdateCheck::ThreeHours => Some(Duration::from_secs(3 * 60 * 60)),
            UpdateCheck::SixHours => Some(Duration::from_secs(6 * 60 * 60)),
            UpdateCheck::Day => Some(Duration::from_secs(24 * 60 * 60)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Prerelease,
}

impl Choice for UpdateChannel {
    const ALL: &'static [Self] = &[UpdateChannel::Stable, UpdateChannel::Prerelease];
    const LABELS: &'static [&'static str] = &["Stable", "Pre-release"];

    fn word(self) -> &'static str {
        match self {
            UpdateChannel::Stable => "stable",
            UpdateChannel::Prerelease => "prerelease",
        }
    }
}
