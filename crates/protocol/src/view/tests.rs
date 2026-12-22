use std::collections::BTreeMap;

use magic_island_domain::session::Provider;
use magic_island_pricing::ModelPrice;
use magic_island_settings::{LIMITS_FROM, LimitsFrom, SpeedWindow};

use super::*;

fn view_away_from_defaults() -> ViewSettings {
    let mut agents = AgentSwitches::default();
    agents.toggle_sessions(Provider::Codex.key());
    agents.toggle_limits(Provider::Claude.key());
    let price = ModelPrice {
        input: 3.0,
        ..ModelPrice::default()
    };
    ViewSettings {
        period: Period::Days30,
        windows: SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::S15,
        },
        speed_shown: true,
        speed_mode: IslandSpeedMode::Combined,
        cache_reads: CacheReads::Skipped,
        share_window: ShareWindow::Week,
        agents,
        prices: PriceSettings {
            prices: BTreeMap::from([("model-a".to_string(), price.into())]),
            groups: BTreeMap::from([("group".to_string(), vec!["model-b".to_string()])]),
        },
    }
}

#[test]
fn every_view_setting_survives_the_switches() {
    let view = view_away_from_defaults();
    let default = ViewSettings::default();
    assert_ne!(view.period, default.period);
    assert_ne!(view.windows.island, default.windows.island);
    assert_ne!(view.windows.row, default.windows.row);
    assert_ne!(view.speed_shown, default.speed_shown);
    assert_ne!(view.speed_mode, default.speed_mode);
    assert_ne!(view.cache_reads, default.cache_reads);
    assert_ne!(view.share_window, default.share_window);
    assert_ne!(view.agents, default.agents);
    assert_ne!(view.prices, default.prices);

    assert_eq!(
        ViewSettings::of(&view.switches(), view.prices.clone()),
        view
    );
}

#[test]
fn the_limits_source_of_the_viewer_stays_at_its_default() {
    let viewer = SpeedWindowSwitches::default();
    viewer
        .choices()
        .set(&LIMITS_FROM, LimitsFrom::Agent(Provider::Codex));

    let rebuilt = ViewSettings::of(&viewer, PriceSettings::default()).switches();

    assert_eq!(rebuilt.choices().get(&LIMITS_FROM), LimitsFrom::default());
}
