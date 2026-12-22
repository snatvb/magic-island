use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use serde::{Serialize, Serializer};
use toml::{Table, Value};

use super::Settings;
use magic_island_domain::limits::LimitKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AlertWindow {
    FiveHour,
    Week,
    Month,
}

impl AlertWindow {
    pub const ALL: [AlertWindow; 3] =
        [AlertWindow::FiveHour, AlertWindow::Week, AlertWindow::Month];

    pub fn of(kind: &LimitKind) -> AlertWindow {
        match kind {
            LimitKind::FiveHour | LimitKind::FiveHourModel(_) => AlertWindow::FiveHour,
            LimitKind::SevenDay | LimitKind::SevenDayModel(_) => AlertWindow::Week,
            LimitKind::Month | LimitKind::MonthPool(_) => AlertWindow::Month,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            AlertWindow::FiveHour => "five_hour",
            AlertWindow::Week => "week",
            AlertWindow::Month => "month",
        }
    }
}

pub const DEFAULT_THRESHOLDS: [u8; 2] = [50, 25];
pub const MAX_THRESHOLDS: usize = 6;
const THRESHOLD_RANGE: RangeInclusive<u8> = 1..=99;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LimitAlerts {
    explicit: BTreeMap<AlertWindow, Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThresholdRejected {
    OutOfRange,
    Duplicate,
    Full,
}

impl LimitAlerts {
    pub fn read(value: &Value) -> LimitAlerts {
        LimitAlerts {
            explicit: AlertWindow::ALL
                .into_iter()
                .filter_map(|window| Some((window, explicit_list(value, window)?)))
                .collect(),
        }
    }

    pub fn is_default(&self) -> bool {
        self.explicit.is_empty()
    }

    pub fn thresholds(&self, window: AlertWindow) -> Vec<u8> {
        self.explicit
            .get(&window)
            .cloned()
            .unwrap_or_else(|| DEFAULT_THRESHOLDS.to_vec())
    }

    pub fn add(&mut self, window: AlertWindow, percent: u8) -> Result<(), ThresholdRejected> {
        if !THRESHOLD_RANGE.contains(&percent) {
            return Err(ThresholdRejected::OutOfRange);
        }
        let mut list = self.thresholds(window);
        if list.contains(&percent) {
            return Err(ThresholdRejected::Duplicate);
        }
        if list.len() >= MAX_THRESHOLDS {
            return Err(ThresholdRejected::Full);
        }
        list.push(percent);
        self.set(window, list);
        Ok(())
    }

    pub fn remove(&mut self, window: AlertWindow, percent: u8) {
        let list = self.thresholds(window);
        if list.contains(&percent) {
            let kept = list
                .into_iter()
                .filter(|&threshold| threshold != percent)
                .collect();
            self.set(window, kept);
        }
    }

    fn set(&mut self, window: AlertWindow, list: Vec<u8>) {
        self.explicit.insert(window, sorted_desc(list));
    }
}

impl Serialize for LimitAlerts {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_map(
            self.explicit
                .iter()
                .map(|(window, list)| (window.key(), list)),
        )
    }
}

fn explicit_list(section: &Value, window: AlertWindow) -> Option<Vec<u8>> {
    let items = section.get(window.key())?.as_array()?;
    Some(sorted_desc(items.iter().filter_map(threshold_in).collect()))
}

fn threshold_in(item: &Value) -> Option<u8> {
    let percent = u8::try_from(item.as_integer()?).ok()?;
    THRESHOLD_RANGE.contains(&percent).then_some(percent)
}

fn sorted_desc(mut list: Vec<u8>) -> Vec<u8> {
    list.sort_unstable_by(|a, b| b.cmp(a));
    list.dedup();
    list.truncate(MAX_THRESHOLDS);
    list
}

pub fn parse_threshold(text: &str) -> Option<u8> {
    let trimmed = text.trim();
    let digits = trimmed.strip_suffix('%').unwrap_or(trimmed).trim_end();
    digits
        .parse::<u8>()
        .ok()
        .filter(|percent| THRESHOLD_RANGE.contains(percent))
}

pub fn with_limit_alerts(text: &str, alerts: &LimitAlerts) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    if alerts.is_default() {
        table.remove("limit_alerts");
    } else {
        table.insert("limit_alerts".to_string(), Value::try_from(alerts).ok()?);
    }
    toml::to_string(&table).ok()
}

#[cfg(test)]
mod tests;
