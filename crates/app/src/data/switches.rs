use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use magic_island_core::settings::{
    ISLAND_SPEED_WINDOW, ROW_SPEED_WINDOW, Settings, SpeedWindow, SpeedWindows,
};

use crate::choice_switches::ChoiceSwitches;

#[derive(Clone, Debug)]
pub struct SpeedWindowSwitches {
    shown: Arc<AtomicBool>,
    choices: Arc<ChoiceSwitches>,
}

impl SpeedWindowSwitches {
    pub fn new(island: SpeedWindow, row: SpeedWindow) -> SpeedWindowSwitches {
        let switches = SpeedWindowSwitches {
            shown: Arc::new(AtomicBool::new(false)),
            choices: Arc::new(ChoiceSwitches::default()),
        };
        switches.choices.set(&ISLAND_SPEED_WINDOW, island);
        switches.choices.set(&ROW_SPEED_WINDOW, row);
        switches
    }

    pub fn from_settings(settings: &Settings) -> SpeedWindowSwitches {
        SpeedWindowSwitches {
            shown: Arc::new(AtomicBool::new(settings.show_speed)),
            choices: Arc::new(ChoiceSwitches::from_settings(settings)),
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
