use super::{Choice, LimitColors, SharePeriod, ShareRings, SpeedWindow};
use toml::{Table, Value};

const RING_COLOR_SLOTS_KEPT: [(&str, &str); 2] = [
    ("outer_on_pace", "on_pace"),
    ("outer_over_pace", "over_pace"),
];

pub(super) fn migrate(table: &mut Table) {
    migrate_pill_speed_window(table);
    migrate_period_word_in_share_rings(table);
    migrate_ring_colors(table);
    migrate_cache_zero(table);
}

const CACHE_KEYS: [&str; 3] = ["cache_read", "cache_write_5m", "cache_write_1h"];

pub(super) fn migrate_cache_zero(table: &mut Table) {
    if table.contains_key("cache_zero_migrated") {
        return;
    }
    if let Some(Value::Table(prices)) = table.get_mut("prices") {
        for entry in prices.iter_mut().map(|(_, value)| value) {
            if let Value::Table(price) = entry {
                drop_zero_cache(price);
                if let Some(Value::Table(tier)) = price.get_mut("long_context") {
                    drop_zero_cache(tier);
                }
            }
        }
    }
    table.insert("cache_zero_migrated".to_string(), Value::Boolean(true));
}

fn drop_zero_cache(table: &mut Table) {
    for key in CACHE_KEYS {
        match table.get(key) {
            Some(Value::Float(value)) if *value == 0.0 => {
                table.remove(key);
            }
            Some(Value::Integer(value)) if *value == 0 => {
                table.remove(key);
            }
            _ => {}
        }
    }
}

fn migrate_ring_colors(table: &mut Table) {
    let Some(Value::Table(ring_colors)) = table.remove("ring_colors") else {
        return;
    };
    if LimitColors::read(table.get("limit_colors")).is_some() {
        return;
    }
    let limit_colors: Table = RING_COLOR_SLOTS_KEPT
        .iter()
        .filter_map(|(old, new)| Some(((*new).to_string(), ring_colors.get(*old)?.clone())))
        .collect();
    table.insert("limit_colors".to_string(), Value::Table(limit_colors));
}

fn migrate_pill_speed_window(table: &mut Table) {
    let Some(pill) = table.remove("pill_speed_window") else {
        return;
    };
    if SpeedWindow::read(table.get("island_speed_window")).is_none() {
        table.insert("island_speed_window".to_string(), pill);
    }
}

fn migrate_period_word_in_share_rings(table: &mut Table) {
    let rings = table.get("share_rings");
    let Some(moved) = SharePeriod::read(rings).filter(|_| ShareRings::read(rings).is_none()) else {
        return;
    };
    table.remove("share_rings");
    if SharePeriod::read(table.get("share_period")).is_none() {
        table.insert(
            "share_period".to_string(),
            Value::String(moved.word().to_string()),
        );
    }
}
