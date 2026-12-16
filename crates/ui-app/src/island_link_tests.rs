use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use magic_island_island::IslandSnapshot;
use magic_island_pricing::PriceTable;
use magic_island_protocol::{Clock, DataEvent};
use magic_island_settings::Settings;
use magic_island_ui_island::IslandWindow;
use magic_island_ui_island::bridge::{DisplaySwitches, IslandOdometers};
use magic_island_ui_island::control::IslandLink;
use magic_island_ui_island::placement::Placed;

use crate::settings_window::{SettingsPanel, SettingsPanelParams};

pub struct IslandParts {
    pub island: slint::Weak<IslandWindow>,
    pub placed: Rc<Cell<Option<Placed>>>,
    pub switches: DisplaySwitches,
    pub clock: Clock,
    pub odometers: Rc<IslandOdometers>,
}

pub fn panel_on_island(
    parts: IslandParts,
    settings: Rc<RefCell<Settings>>,
    settings_file: Option<PathBuf>,
    data_events: Sender<DataEvent>,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
) -> Rc<SettingsPanel> {
    let speed = parts.switches.speed.clone();
    let link = IslandLink {
        island: parts.island,
        placed: parts.placed,
        switches: parts.switches,
        odometers: parts.odometers,
        clock: parts.clock,
        latest: Arc::clone(&latest),
    };
    SettingsPanel::new(SettingsPanelParams {
        island: Rc::new(link),
        settings,
        settings_file,
        data_events,
        latest,
        speed,
        table: PriceTable::embedded(),
    })
}
