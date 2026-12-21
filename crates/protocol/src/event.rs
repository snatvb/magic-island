use std::path::PathBuf;

use chrono::{DateTime, Utc};
use magic_island_domain::compare::CompareQuery;
use magic_island_domain::limits::LimitWindow;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_pricing::PriceSettings;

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
}
