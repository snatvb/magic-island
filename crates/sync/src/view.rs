use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use magic_island_domain::period::Period;
use magic_island_pricing::{CacheReads, PriceOverride, PriceSettings};
use magic_island_protocol::ViewSettings;
use magic_island_settings::{
    AgentSwitches, IslandSpeedMode, ShareWindow, SpeedWindow, SpeedWindows,
};

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
pub(crate) struct ViewState {
    #[serde(with = "choice_word")]
    period: Period,
    #[serde(with = "choice_word")]
    island_window: SpeedWindow,
    #[serde(with = "choice_word")]
    row_window: SpeedWindow,
    speed_shown: bool,
    #[serde(with = "choice_word")]
    speed_mode: IslandSpeedMode,
    #[serde(with = "choice_word")]
    cache_reads: CacheReads,
    #[serde(with = "choice_word")]
    share_window: ShareWindow,
    #[serde(default, skip_serializing_if = "AgentSwitches::is_empty")]
    agents: AgentSwitches,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    prices: BTreeMap<String, PriceOverride>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    groups: BTreeMap<String, Vec<String>>,
}

impl ViewState {
    pub(crate) fn of(view: &ViewSettings) -> ViewState {
        ViewState {
            period: view.period,
            island_window: view.windows.island,
            row_window: view.windows.row,
            speed_shown: view.speed_shown,
            speed_mode: view.speed_mode,
            cache_reads: view.cache_reads,
            share_window: view.share_window,
            agents: view.agents.clone(),
            prices: view.prices.prices.clone(),
            groups: view.prices.groups.clone(),
        }
    }

    pub(crate) fn into_view(self) -> ViewSettings {
        ViewSettings {
            period: self.period,
            windows: SpeedWindows {
                island: self.island_window,
                row: self.row_window,
            },
            speed_shown: self.speed_shown,
            speed_mode: self.speed_mode,
            cache_reads: self.cache_reads,
            share_window: self.share_window,
            agents: self.agents,
            prices: PriceSettings {
                prices: self.prices,
                groups: self.groups,
            },
        }
    }
}

pub(crate) mod choice_word {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    use magic_island_settings::Choice;

    pub(crate) fn serialize<C: Choice, S: Serializer>(
        choice: &C,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(choice.word())
    }

    pub(crate) fn deserialize<'de, C: Choice, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<C, D::Error> {
        let word = String::deserialize(deserializer)?;
        C::of_word(&word).ok_or_else(|| D::Error::custom("unknown choice word"))
    }
}
