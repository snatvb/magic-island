use magic_island_domain::period::Period;
use magic_island_pricing::{CacheReads, PriceSettings};
use magic_island_settings::{
    AgentSwitches, ISLAND_SPEED_MODE, IslandSpeedMode, PERIOD, RING_CACHE_READS, SHARE_WINDOW,
    ShareWindow, SpeedWindows,
};

use crate::SpeedWindowSwitches;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewSettings {
    pub period: Period,
    pub windows: SpeedWindows,
    pub speed_shown: bool,
    pub speed_mode: IslandSpeedMode,
    pub cache_reads: CacheReads,
    pub share_window: ShareWindow,
    pub agents: AgentSwitches,
    pub prices: PriceSettings,
}

impl ViewSettings {
    pub fn of(switches: &SpeedWindowSwitches, prices: PriceSettings) -> ViewSettings {
        let choices = switches.choices();
        ViewSettings {
            period: choices.get(&PERIOD),
            windows: switches.windows(),
            speed_shown: switches.shown(),
            speed_mode: choices.get(&ISLAND_SPEED_MODE),
            cache_reads: choices.get(&RING_CACHE_READS),
            share_window: choices.get(&SHARE_WINDOW),
            agents: switches.agents(),
            prices,
        }
    }

    pub fn switches(&self) -> SpeedWindowSwitches {
        let switches = SpeedWindowSwitches::from(self.windows);
        switches.set_shown(self.speed_shown);
        switches.set_agents(self.agents.clone());
        let choices = switches.choices();
        choices.set(&PERIOD, self.period);
        choices.set(&ISLAND_SPEED_MODE, self.speed_mode);
        choices.set(&RING_CACHE_READS, self.cache_reads);
        choices.set(&SHARE_WINDOW, self.share_window);
        switches
    }
}

#[cfg(test)]
mod tests;
