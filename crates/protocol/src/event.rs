use std::path::PathBuf;

use chrono::{DateTime, Utc};
use magic_island_domain::compare::CompareQuery;
use magic_island_domain::limits::LimitWindow;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_pricing::PriceSettings;

use crate::ViewSettings;

pub type Clock = Box<dyn Fn() -> DateTime<Utc> + Send>;

#[derive(Debug, Clone, PartialEq)]
pub enum DataEvent {
    Changed {
        provider: Provider,
        paths: Vec<PathBuf>,
    },
    Refresh,
    Limits {
        provider: Provider,
        windows: Vec<LimitWindow>,
        problem: Option<String>,
    },
    Prices(PriceSettings),
    ViewChanged,
    UsageRequested(UsagePeriod),
    CompareRequested(CompareQuery),
    PeersWanted(bool),
    PeerView {
        peer: String,
        view: Option<Box<ViewSettings>>,
    },
    PeerUsageRequested {
        peer: String,
        period: UsagePeriod,
    },
}
