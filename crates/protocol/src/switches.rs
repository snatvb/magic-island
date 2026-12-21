use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use magic_island_domain::session::Provider;
use magic_island_settings::{
    AgentSwitches, ISLAND_SPEED_WINDOW, ROW_SPEED_WINDOW, Settings, SpeedWindow, SpeedWindows,
};

use crate::ChoiceSwitches;

#[derive(Clone, Debug)]
pub struct SpeedWindowSwitches {
    shown: Arc<AtomicBool>,
    choices: Arc<ChoiceSwitches>,
    agents: Arc<RwLock<AgentSwitches>>,
}

impl SpeedWindowSwitches {
    pub fn new(island: SpeedWindow, row: SpeedWindow) -> SpeedWindowSwitches {
        let switches = SpeedWindowSwitches {
            shown: Arc::new(AtomicBool::new(false)),
            choices: Arc::new(ChoiceSwitches::default()),
            agents: Arc::new(RwLock::new(AgentSwitches::default())),
        };
        switches.choices.set(&ISLAND_SPEED_WINDOW, island);
        switches.choices.set(&ROW_SPEED_WINDOW, row);
        switches
    }

    pub fn from_settings(settings: &Settings) -> SpeedWindowSwitches {
        SpeedWindowSwitches {
            shown: Arc::new(AtomicBool::new(settings.show_speed)),
            choices: Arc::new(ChoiceSwitches::from_settings(settings)),
            agents: Arc::new(RwLock::new(settings.agents.clone())),
        }
    }

    pub fn choices(&self) -> &ChoiceSwitches {
        &self.choices
    }

    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }

    pub fn set_shown(&self, shown: bool) {
        self.shown.store(shown, Ordering::Relaxed);
    }

    pub fn windows(&self) -> SpeedWindows {
        SpeedWindows {
            island: self.choices.get(&ISLAND_SPEED_WINDOW),
            row: self.choices.get(&ROW_SPEED_WINDOW),
        }
    }

    pub fn agents(&self) -> AgentSwitches {
        self.agents
            .read()
            .map(|agents| agents.clone())
            .unwrap_or_default()
    }

    pub fn set_agents(&self, agents: AgentSwitches) {
        *self.agents.write().unwrap_or_else(PoisonError::into_inner) = agents;
    }

    pub fn sessions_shown(&self, provider: Provider) -> bool {
        self.agent_shown(|agents| agents.sessions_shown(provider))
    }

    pub fn limits_shown(&self, provider: Provider) -> bool {
        self.agent_shown(|agents| agents.limits_shown(provider))
    }

    fn agent_shown(&self, shown: impl FnOnce(&AgentSwitches) -> bool) -> bool {
        match self.agents.read() {
            Ok(agents) => shown(&agents),
            Err(_) => true,
        }
    }
}

impl From<SpeedWindows> for SpeedWindowSwitches {
    fn from(windows: SpeedWindows) -> SpeedWindowSwitches {
        SpeedWindowSwitches::new(windows.island, windows.row)
    }
}

impl Default for SpeedWindowSwitches {
    fn default() -> SpeedWindowSwitches {
        SpeedWindowSwitches::from(SpeedWindows::default())
    }
}
