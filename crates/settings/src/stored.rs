use super::*;

use crate::migrate::migrate_cache_zero;
use magic_island_pricing::ModelPrice;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    Redraw,
    Rebuild,
    RedrawAndRebuild,
    Recount,
}

impl Refresh {
    pub fn wakes_data(self) -> bool {
        matches!(self, Refresh::Rebuild | Refresh::RedrawAndRebuild)
    }

    pub fn redraws(self) -> bool {
        matches!(self, Refresh::Redraw | Refresh::RedrawAndRebuild)
    }

    pub fn recounts(self) -> bool {
        self == Refresh::Recount
    }
}

pub struct Stored<C> {
    pub key: &'static str,
    pub retired: &'static [&'static str],
    pub not_saved: &'static str,
    pub field: fn(&mut Settings) -> &mut C,
    pub refresh: Refresh,
}

pub const SHARE_RINGS: Stored<ShareRings> = Stored {
    key: "share_rings",
    retired: &[],
    not_saved: "the share rings were not saved",
    field: |settings| &mut settings.share_rings,
    refresh: Refresh::Redraw,
};

pub const SHARE_PERIOD: Stored<SharePeriod> = Stored {
    key: "share_period",
    retired: &[],
    not_saved: "the share period was not saved",
    field: |settings| &mut settings.share_period,
    refresh: Refresh::Redraw,
};

pub const RING_CACHE_READS: Stored<CacheReads> = Stored {
    key: "ring_cache_reads",
    retired: &[],
    not_saved: "the cache reads choice was not saved",
    field: |settings| &mut settings.ring_cache_reads,
    refresh: Refresh::Rebuild,
};

pub const PERIOD: Stored<Period> = Stored {
    key: "period",
    retired: &[],
    not_saved: "the period was not saved",
    field: |settings| &mut settings.period,
    refresh: Refresh::Rebuild,
};

pub const LIMIT_RING: Stored<LimitRingMode> = Stored {
    key: "limit_ring",
    retired: &[],
    not_saved: "the limit ring was not saved",
    field: |settings| &mut settings.limit_ring,
    refresh: Refresh::Redraw,
};

pub const LIMITS_FROM: Stored<LimitsFrom> = Stored {
    key: "limits_from",
    retired: &[],
    not_saved: "the limits source was not saved",
    field: |settings| &mut settings.limits_from,
    refresh: Refresh::Rebuild,
};

pub const GROK_NAME: Stored<GrokName> = Stored {
    key: "grok_name",
    retired: &[],
    not_saved: "the Grok Build name was not saved",
    field: |settings| &mut settings.grok_name,
    refresh: Refresh::Redraw,
};

pub const OUTER_RING: Stored<OuterRing> = Stored {
    key: "outer_ring",
    retired: &[],
    not_saved: "the outer ring was not saved",
    field: |settings| &mut settings.outer_ring,
    refresh: Refresh::Redraw,
};

pub const SHARE_WINDOW: Stored<ShareWindow> = Stored {
    key: "share_window",
    retired: &[],
    not_saved: "the limit share window was not saved",
    field: |settings| &mut settings.share_window,
    refresh: Refresh::RedrawAndRebuild,
};

pub const TIME_MARK: Stored<TimeMark> = Stored {
    key: "time_mark",
    retired: &[],
    not_saved: "the time mark was not saved",
    field: |settings| &mut settings.time_mark,
    refresh: Refresh::Redraw,
};

pub const CHECK_UPDATES: Stored<UpdateCheck> = Stored {
    key: "check_updates",
    retired: &[],
    not_saved: "the update check was not saved",
    field: |settings| &mut settings.check_updates,
    refresh: Refresh::Redraw,
};

pub const UPDATE_CHANNEL: Stored<UpdateChannel> = Stored {
    key: "update_channel",
    retired: &[],
    not_saved: "the update channel was not saved",
    field: |settings| &mut settings.update_channel,
    refresh: Refresh::Redraw,
};

pub const ISLAND_SPEED_MODE: Stored<IslandSpeedMode> = Stored {
    key: "island_speed_mode",
    retired: &[],
    not_saved: "the island speed mode was not saved",
    field: |settings| &mut settings.island_speed_mode,
    refresh: Refresh::RedrawAndRebuild,
};

pub const ISLAND_SPEED_WINDOW: Stored<SpeedWindow> = Stored {
    key: "island_speed_window",
    retired: &["pill_speed_window"],
    not_saved: "the island speed window was not saved",
    field: |settings| &mut settings.island_speed_window,
    refresh: Refresh::Rebuild,
};

pub const ROW_SPEED_WINDOW: Stored<SpeedWindow> = Stored {
    key: "row_speed_window",
    retired: &[],
    not_saved: "the row speed window was not saved",
    field: |settings| &mut settings.row_speed_window,
    refresh: Refresh::Rebuild,
};

pub const MACHINES_IN_ISLAND: Stored<CountedMachines> = Stored {
    key: "machines_in_island",
    retired: &[],
    not_saved: "the machines counted in the island were not saved",
    field: |settings| &mut settings.machines_in_island,
    refresh: Refresh::Recount,
};

pub const MACHINES_IN_ROWS: Stored<CountedMachines> = Stored {
    key: "machines_in_rows",
    retired: &[],
    not_saved: "the machines counted in the sessions were not saved",
    field: |settings| &mut settings.machines_in_rows,
    refresh: Refresh::Recount,
};

pub const MACHINES_IN_TOTALS: Stored<CountedMachines> = Stored {
    key: "machines_in_totals",
    retired: &[],
    not_saved: "the machines counted in the totals were not saved",
    field: |settings| &mut settings.machines_in_totals,
    refresh: Refresh::Recount,
};

pub const MACHINES_IN_LIMITS: Stored<CountedMachines> = Stored {
    key: "machines_in_limits",
    retired: &[],
    not_saved: "the machines shown in the limits were not saved",
    field: |settings| &mut settings.machines_in_limits,
    refresh: Refresh::Redraw,
};

pub const MACHINES_LOOK: Stored<MachinesLook> = Stored {
    key: "machines_look",
    retired: &[],
    not_saved: "the look of the machines was not saved",
    field: |settings| &mut settings.machines_look,
    refresh: Refresh::Redraw,
};

pub trait AnyChoice: Sync {
    fn key(&self) -> &'static str;
    fn not_saved(&self) -> &'static str;
    fn retired(&self) -> &'static [&'static str];
    fn refresh(&self) -> Refresh;
    fn labels(&self) -> Vec<String>;
    fn word_at(&self, index: u8) -> Option<&'static str>;
    fn index_in(&self, settings: &mut Settings) -> u8;
    fn set_index(&self, settings: &mut Settings, index: u8) -> bool;
}

impl<C: Choice + Sync> AnyChoice for Stored<C> {
    fn key(&self) -> &'static str {
        self.key
    }

    fn not_saved(&self) -> &'static str {
        self.not_saved
    }

    fn retired(&self) -> &'static [&'static str] {
        self.retired
    }

    fn refresh(&self) -> Refresh {
        self.refresh
    }

    fn labels(&self) -> Vec<String> {
        labels::<C>()
    }

    fn word_at(&self, index: u8) -> Option<&'static str> {
        C::ALL.get(usize::from(index)).map(|choice| choice.word())
    }

    fn index_in(&self, settings: &mut Settings) -> u8 {
        (self.field)(settings).index()
    }

    fn set_index(&self, settings: &mut Settings, index: u8) -> bool {
        let Some(value) = C::ALL.get(usize::from(index)) else {
            return false;
        };
        *(self.field)(settings) = *value;
        true
    }
}

pub const CHOICES: &[&dyn AnyChoice] = &[
    &PERIOD,
    &SHARE_RINGS,
    &SHARE_PERIOD,
    &RING_CACHE_READS,
    &LIMITS_FROM,
    &LIMIT_RING,
    &OUTER_RING,
    &SHARE_WINDOW,
    &TIME_MARK,
    &CHECK_UPDATES,
    &UPDATE_CHANNEL,
    &ISLAND_SPEED_MODE,
    &ISLAND_SPEED_WINDOW,
    &ROW_SPEED_WINDOW,
    &GROK_NAME,
    &MACHINES_IN_ISLAND,
    &MACHINES_IN_ROWS,
    &MACHINES_IN_TOTALS,
    &MACHINES_IN_LIMITS,
    &MACHINES_LOOK,
];

pub fn choice_slot(key: &str) -> Option<usize> {
    CHOICES.iter().position(|choice| choice.key() == key)
}

pub fn with_position(text: &str, position: &Position) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    table.insert(
        "position".to_string(),
        toml::Value::try_from(position).ok()?,
    );
    toml::to_string(&table).ok()
}

pub fn with_drag_hint_seen(text: &str) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    table.insert("drag_hint_seen".to_string(), toml::Value::Boolean(true));
    toml::to_string(&table).ok()
}

pub fn with_show_speed(text: &str, show_speed: bool) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    table.insert("show_speed".to_string(), toml::Value::Boolean(show_speed));
    toml::to_string(&table).ok()
}

pub fn with_choice_index(text: &str, choice: &dyn AnyChoice, index: u8) -> Option<String> {
    let word = choice.word_at(index)?;
    with_word(text, choice.key(), choice.retired(), word)
}

pub fn with_island_size(text: &str, size: IslandSize) -> Option<String> {
    with_word(text, "island_size", &[], size.word())
}

fn with_word(text: &str, key: &str, retired: &[&str], word: &str) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    table.insert(key.to_string(), toml::Value::String(word.to_string()));
    for old in retired {
        table.remove(*old);
    }
    toml::to_string(&table).ok()
}

pub fn with_font(text: &str, family: Option<&str>) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    match family {
        Some(family) => {
            table.insert("font".to_string(), toml::Value::String(family.to_string()));
        }
        None => {
            table.remove("font");
        }
    }
    toml::to_string(&table).ok()
}

pub fn with_price_changes(
    text: &str,
    changes: &BTreeMap<String, Option<PriceOverride>>,
) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    let mut prices = match table.remove("prices") {
        None => toml::Table::new(),
        Some(toml::Value::Table(prices)) => prices,
        Some(_) => return None,
    };
    for (model, change) in changes {
        match change {
            Some(override_) => {
                let kept = match prices.remove(model) {
                    Some(toml::Value::Table(entry)) => Some(entry),
                    _ => None,
                };
                prices.insert(
                    model.clone(),
                    toml::Value::Table(price_entry(override_, kept)),
                );
            }
            None => {
                prices.remove(model);
            }
        }
    }
    if !prices.is_empty() {
        table.insert("prices".to_string(), toml::Value::Table(prices));
    }
    toml::to_string(&table).ok()
}

pub fn with_model_groups(text: &str, groups: &BTreeMap<String, Vec<String>>) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    if groups.is_empty() {
        table.remove("model_groups");
    } else {
        table.insert(
            "model_groups".to_string(),
            toml::Value::try_from(groups).ok()?,
        );
    }
    toml::to_string(&table).ok()
}

pub fn with_compare_against(text: &str, against: &[String]) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: toml::Table = toml::from_str(text).ok()?;
    migrate_cache_zero(&mut table);
    let models: Vec<toml::Value> = against
        .iter()
        .map(|model| toml::Value::String(model.clone()))
        .collect();
    table.insert("compare_against".to_string(), toml::Value::Array(models));
    toml::to_string(&table).ok()
}

fn price_fields(price: &ModelPrice) -> Vec<(&'static str, f64)> {
    let mut fields = vec![("input", price.input), ("output", price.output)];
    if let Some(value) = price.cache_read {
        fields.push(("cache_read", value));
    }
    if let Some(value) = price.cache_write_5m {
        fields.push(("cache_write_5m", value));
    }
    if let Some(value) = price.cache_write_1h {
        fields.push(("cache_write_1h", value));
    }
    fields
}

const PRICE_KEYS: [&str; 5] = [
    "input",
    "output",
    "cache_read",
    "cache_write_5m",
    "cache_write_1h",
];

fn price_entry(override_: &PriceOverride, kept: Option<toml::Table>) -> toml::Table {
    let mut entry = kept.unwrap_or_default();
    match override_ {
        PriceOverride::Custom { price, based_on } => {
            entry.remove("same_as");
            for key in PRICE_KEYS {
                entry.remove(key);
            }
            for (key, value) in price_fields(price) {
                entry.insert(key.to_string(), toml::Value::Float(value));
            }
            match price.long_context.as_deref() {
                Some(tier) => {
                    let mut tier_table = match entry.remove("long_context") {
                        Some(toml::Value::Table(table)) => table,
                        _ => toml::Table::new(),
                    };
                    tier_table.insert(
                        "above_prompt_tokens".to_string(),
                        toml::Value::Integer(tier.above_prompt_tokens as i64),
                    );
                    for key in PRICE_KEYS {
                        tier_table.remove(key);
                    }
                    for (key, value) in price_fields(&tier.price) {
                        tier_table.insert(key.to_string(), toml::Value::Float(value));
                    }
                    entry.insert("long_context".to_string(), toml::Value::Table(tier_table));
                }
                None => {
                    entry.remove("long_context");
                }
            }
            match based_on {
                Some(model) => {
                    entry.insert("based_on".to_string(), toml::Value::String(model.clone()));
                }
                None => {
                    entry.remove("based_on");
                }
            }
        }
        PriceOverride::Linked { model } => {
            let dropped = [
                "input",
                "output",
                "cache_read",
                "cache_write_5m",
                "cache_write_1h",
                "long_context",
                "based_on",
            ];
            for key in dropped {
                entry.remove(key);
            }
            entry.insert("same_as".to_string(), toml::Value::String(model.clone()));
        }
    }
    entry
}
