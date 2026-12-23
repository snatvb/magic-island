use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

use super::migrate::migrate;
use super::{Settings, SyncSettings};

#[cfg(test)]
mod tests;

const KEPT_BY_MACHINE: [&str; 6] = [
    "position",
    "sync",
    "island_size",
    "font",
    "drag_hint_seen",
    "cache_zero_migrated",
];
const PRICE_SECTIONS: [&str; 2] = ["prices", "model_groups"];

pub type SharedEntries = BTreeMap<String, SharedEntry>;
pub type SharedChanges = BTreeMap<String, Option<Value>>;
type SharedValues = BTreeMap<String, Value>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SharedParts {
    pub settings: bool,
    pub prices: bool,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SharedEntry {
    pub at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SharedNews {
    pub parts: SharedParts,
    pub entries: SharedEntries,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SharedBook {
    #[serde(default)]
    entries: SharedEntries,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    misread: BTreeMap<String, Misread>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Misread {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
}

impl SharedParts {
    pub const ALL: SharedParts = SharedParts {
        settings: true,
        prices: true,
    };
    pub const SETTINGS: SharedParts = SharedParts {
        settings: true,
        prices: false,
    };
    pub const PRICES: SharedParts = SharedParts {
        settings: false,
        prices: true,
    };

    pub fn of(sync: &SyncSettings) -> SharedParts {
        SharedParts {
            settings: sync.share_settings,
            prices: sync.share_prices,
        }
    }

    pub fn is_empty(self) -> bool {
        self == SharedParts::default()
    }

    fn include(self, key: &str) -> bool {
        match key.split_once('/') {
            Some((section, _)) => self.prices && PRICE_SECTIONS.contains(&section),
            None => {
                self.settings && !KEPT_BY_MACHINE.contains(&key) && !PRICE_SECTIONS.contains(&key)
            }
        }
    }
}

impl SharedEntry {
    fn beats(&self, other: &SharedEntry) -> bool {
        (self.at, self.text()) > (other.at, other.text())
    }

    fn text(&self) -> String {
        self.value
            .as_ref()
            .map(Value::to_string)
            .unwrap_or_default()
    }
}

impl SharedBook {
    pub fn from_toml(text: &str) -> Option<SharedBook> {
        toml::from_str(text).ok()
    }

    pub fn to_toml(&self) -> Option<String> {
        toml::to_string(self).ok()
    }

    pub fn entries(&self, parts: SharedParts) -> SharedEntries {
        let shared = self.entries.iter().filter(|(key, _)| parts.include(key));
        shared
            .map(|(key, entry)| (key.clone(), entry.clone()))
            .collect()
    }

    pub fn observe(&mut self, settings: &Settings, parts: SharedParts, now: i64) {
        let here = shared_values(settings, parts);
        let untouched = shared_values(&Settings::default(), parts);
        for key in self.known_or_in(&here, parts) {
            let value = here.get(&key);
            if value != self.last_seen(&key, &untouched) {
                self.record(&key, value, now);
            }
        }
    }

    pub fn forget_lost(&mut self, settings: &Settings, parts: SharedParts) {
        let here = shared_values(settings, parts);
        let untouched = shared_values(&Settings::default(), parts);
        self.entries.retain(|key, entry| {
            let value = here.get(key);
            let is_lost = value == untouched.get(key) && value != entry.value.as_ref();
            !parts.include(key) || !is_lost
        });
        self.misread.retain(|key, _| self.entries.contains_key(key));
    }

    pub fn claim(&mut self, settings: &Settings, parts: SharedParts, now: i64) {
        let here = shared_values(settings, parts);
        for key in self.known_or_in(&here, parts) {
            self.record(&key, here.get(&key), now);
        }
    }

    pub fn merge(&mut self, others: &SharedEntries, parts: SharedParts) {
        for (key, entry) in others.iter().filter(|(key, _)| parts.include(key)) {
            if self.entries.get(key).is_none_or(|known| entry.beats(known)) {
                self.entries.insert(key.clone(), entry.clone());
                self.misread.remove(key);
            }
        }
    }

    pub fn settle(&mut self, settings: &Settings, parts: SharedParts) -> Settings {
        let shared = self.entries(parts);
        let here = shared_values(settings, parts);
        let news = shared
            .iter()
            .map(|(key, entry)| (key.as_str(), entry.value.as_ref()))
            .filter(|(key, value)| here.get(*key) != *value);
        let settled = with_values(settings, &news.collect::<Vec<_>>());
        let read = shared_values(&settled, parts);
        for (key, entry) in shared {
            let value = read.get(&key).cloned();
            if value == entry.value {
                self.misread.remove(&key);
            } else {
                self.misread.insert(key, Misread { value });
            }
        }
        settled
    }

    fn known_or_in(&self, here: &SharedValues, parts: SharedParts) -> BTreeSet<String> {
        let known = self.entries.keys().filter(|key| parts.include(key));
        known.chain(here.keys()).cloned().collect()
    }

    fn last_seen<'a>(&'a self, key: &str, untouched: &'a SharedValues) -> Option<&'a Value> {
        if let Some(misread) = self.misread.get(key) {
            return misread.value.as_ref().or_else(|| untouched.get(key));
        }
        match self.entries.get(key) {
            Some(entry) => entry.value.as_ref(),
            None => untouched.get(key),
        }
    }

    fn record(&mut self, key: &str, value: Option<&Value>, now: i64) {
        if value.is_none() && self.is_from_another_version(key) {
            return;
        }
        let after_known = self
            .entries
            .get(key)
            .map(|known| known.at.saturating_add(1));
        let entry = SharedEntry {
            at: after_known.map_or(now, |after| after.max(now)),
            value: value.cloned(),
        };
        self.entries.insert(key.to_string(), entry);
        self.misread.remove(key);
    }

    fn is_from_another_version(&self, key: &str) -> bool {
        let known = self.entries.get(key).and_then(|entry| entry.value.as_ref());
        known.is_some_and(|value| {
            let read = with_values(&Settings::default(), &[(key, Some(value))]);
            !shared_values(&read, SharedParts::ALL).contains_key(key)
        })
    }
}

pub fn undated_entries(settings: &Settings, parts: SharedParts) -> SharedEntries {
    let values = shared_values(settings, parts).into_iter();
    values
        .map(|(key, value)| {
            let value = Some(value);
            (
                key,
                SharedEntry {
                    at: i64::MIN,
                    value,
                },
            )
        })
        .collect()
}

pub fn differs_from(settings: &Settings, others: &SharedEntries, parts: SharedParts) -> bool {
    let here = shared_values(settings, parts);
    let mut shared = others.iter().filter(|(key, _)| parts.include(key));
    shared.any(|(key, entry)| here.get(key) != entry.value.as_ref())
}

pub fn taken_from(settings: &Settings, others: &SharedEntries, parts: SharedParts) -> Settings {
    let untouched = shared_values(&Settings::default(), parts);
    let here = shared_values(settings, parts);
    let keys = here.keys().chain(others.keys());
    let theirs = keys.filter(|key| parts.include(key)).map(|key| {
        let value = match others.get(key) {
            Some(entry) => entry.value.as_ref(),
            None => untouched.get(key),
        };
        (key.as_str(), value)
    });
    with_values(settings, &theirs.collect::<Vec<_>>())
}

pub fn shared_changes(before: &Settings, after: &Settings) -> SharedChanges {
    let values = |settings| shared_values(settings, SharedParts::ALL);
    let (before, after) = (values(before), values(after));
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|key| (key.clone(), after.get(key).cloned()))
        .collect()
}

pub fn with_shared_changes(text: &str, changes: &SharedChanges) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    migrate(&mut table);
    for (key, value) in changes {
        put(&mut table, key, value.as_ref())?;
    }
    toml::to_string(&table).ok()
}

pub fn with_whole(text: &str, settings: &Settings) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    migrate(&mut table);
    table.extend(Table::try_from(settings).ok()?);
    toml::to_string(&table).ok()
}

fn shared_values(settings: &Settings, parts: SharedParts) -> SharedValues {
    let table = Table::try_from(settings).unwrap_or_default();
    let mut values = SharedValues::new();
    for (key, value) in table {
        match value {
            Value::Table(rows) if PRICE_SECTIONS.contains(&key.as_str()) => {
                values.extend(
                    rows.into_iter()
                        .map(|(name, row)| (format!("{key}/{name}"), row)),
                );
            }
            value => {
                values.insert(key, value);
            }
        }
    }
    values.retain(|key, value| parts.include(key) && is_finite(value));
    values
}

fn with_values(settings: &Settings, values: &[(&str, Option<&Value>)]) -> Settings {
    read_with(settings, values).unwrap_or_else(|| {
        values.iter().fold(settings.clone(), |read, value| {
            read_with(&read, &[*value]).unwrap_or(read)
        })
    })
}

fn read_with(settings: &Settings, values: &[(&str, Option<&Value>)]) -> Option<Settings> {
    let mut table = Table::try_from(settings).ok()?;
    for (key, value) in values {
        put(&mut table, key, *value)?;
    }
    Value::Table(table).try_into().ok()
}

fn put(table: &mut Table, key: &str, value: Option<&Value>) -> Option<()> {
    let Some((section, name)) = key.split_once('/') else {
        put_row(table, key, value);
        return Some(());
    };
    let mut rows = match table.remove(section) {
        None => Table::new(),
        Some(Value::Table(rows)) => rows,
        Some(_) => return None,
    };
    put_row(&mut rows, name, value);
    if !rows.is_empty() {
        table.insert(section.to_string(), Value::Table(rows));
    }
    Some(())
}

fn put_row(rows: &mut Table, name: &str, value: Option<&Value>) {
    match value {
        Some(value) => rows.insert(name.to_string(), value.clone()),
        None => rows.remove(name),
    };
}

fn is_finite(value: &Value) -> bool {
    match value {
        Value::Float(number) => number.is_finite(),
        Value::Array(items) => items.iter().all(is_finite),
        Value::Table(rows) => rows.iter().all(|(_, row)| is_finite(row)),
        _ => true,
    }
}
