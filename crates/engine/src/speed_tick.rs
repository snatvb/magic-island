use std::time::Duration;

use magic_island_island::IslandSnapshot;
use magic_island_protocol::SpeedWindowSwitches;
use magic_island_settings::{
    ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, ROW_SPEED_WINDOW, SpeedWindow,
};

const SPEED_REBUILD: Duration = Duration::from_secs(5);

pub(super) fn speed_rebuild_interval(window: SpeedWindow) -> Duration {
    SPEED_REBUILD.min(Duration::from_secs_f64(window.seconds() as f64 / 2.0))
}

pub(super) fn shown_speed_interval(
    switches: &SpeedWindowSwitches,
    snapshot: &IslandSnapshot,
) -> Option<Duration> {
    if !switches.shown() {
        return None;
    }
    let choices = switches.choices();
    let island_has_speed = match choices.get(&ISLAND_SPEED_MODE) {
        IslandSpeedMode::Throughput => snapshot.live_tokens_per_second.is_some(),
        IslandSpeedMode::Combined => snapshot.combined.is_some(),
    };
    let island =
        island_has_speed.then(|| speed_rebuild_interval(choices.get(&ISLAND_SPEED_WINDOW)));
    let rows =
        any_row_has_speed(snapshot).then(|| speed_rebuild_interval(choices.get(&ROW_SPEED_WINDOW)));
    island.into_iter().chain(rows).min()
}

fn any_row_has_speed(snapshot: &IslandSnapshot) -> bool {
    snapshot
        .rows
        .iter()
        .flat_map(|row| std::iter::once(row).chain(&row.children))
        .any(|row| row.tokens_per_second.is_some())
}
