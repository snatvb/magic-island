use super::{Choice, SharePeriod, ShareRings, SpeedWindow};
use toml::{Table, Value};

pub(super) fn migrate(table: &mut Table) {
    migrate_pill_speed_window(table);
    migrate_period_word_in_share_rings(table);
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
