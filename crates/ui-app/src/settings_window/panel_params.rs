use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use magic_island_island::IslandSnapshot;
use magic_island_pricing::PriceTable;
use magic_island_protocol::{DataEvent, SpeedWindowSwitches};
use magic_island_settings::Settings;
use magic_island_ui_kit::island_control::IslandControl;

use super::machines::MachinesControl;

pub struct SettingsPanelParams {
    pub island: Rc<dyn IslandControl>,
    pub settings: Rc<RefCell<Settings>>,
    pub settings_file: Option<PathBuf>,
    pub data_events: Sender<DataEvent>,
    pub latest: Arc<Mutex<Option<IslandSnapshot>>>,
    pub speed: SpeedWindowSwitches,
    pub table: PriceTable,
    pub machines: Rc<dyn MachinesControl>,
}
