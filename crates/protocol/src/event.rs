use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use magic_island_domain::compare::CompareQuery;
use magic_island_domain::limits::LimitWindow;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_pricing::PriceOverride;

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
    },
    Prices(BTreeMap<String, PriceOverride>),
    ViewChanged,
    UsageRequested(UsagePeriod),
    CompareRequested(CompareQuery),
}
