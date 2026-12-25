use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use magic_island_island::IslandSnapshot;
use magic_island_protocol::{Clock, DataEvent, HubStatus, MachineWish, WishRefusal, Wishes};
use magic_island_settings::{Settings, SyncSettings};
use magic_island_ui_island::IslandWindow;
use magic_island_ui_island::bridge::{DisplaySwitches, IslandOdometers};
use magic_island_ui_island::control::IslandLink;
use magic_island_ui_island::placement::Placed;
use magic_island_update::Version;

use crate::settings_window::{MachinesControl, SettingsPanel, SettingsPanelParams};
use crate::test_prices::test_prices;

pub struct SyncOff;

impl MachinesControl for SyncOff {
    fn apply(&self, _sync: &SyncSettings) {}

    fn recount(&self) {}

    fn status(&self) -> Option<HubStatus> {
        None
    }

    fn want(&self, _host: &str, _wish: MachineWish) -> Result<(), WishRefusal> {
        Err(WishRefusal::NotReachable)
    }

    fn take_wishes(&self) -> Wishes {
        Wishes::default()
    }

    fn newest_version(&self) -> Version {
        Version {
            major: 0,
            minor: 14,
            patch: 0,
        }
    }
}

macro_rules! shares_nothing {
    ($control:ty) => {
        impl crate::settings_window::ShareControl for $control {
            fn now(&self) -> i64 {
                0
            }

            fn stored_book(&self) -> magic_island_settings::SharedBook {
                Default::default()
            }

            fn store_book(&self, _book: &magic_island_settings::SharedBook) {}

            fn share(&self, _news: magic_island_settings::SharedNews) {}

            fn take_news(&self) -> bool {
                false
            }

            fn copies(&self) -> Vec<magic_island_protocol::MachineCopy> {
                Vec::new()
            }
        }
    };
}
pub(crate) use shares_nothing;

shares_nothing!(SyncOff);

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
    panel_with_machines(
        parts,
        settings,
        settings_file,
        data_events,
        latest,
        Rc::new(SyncOff),
    )
}

pub fn panel_with_machines(
    parts: IslandParts,
    settings: Rc<RefCell<Settings>>,
    settings_file: Option<PathBuf>,
    data_events: Sender<DataEvent>,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
    machines: Rc<dyn MachinesControl>,
) -> Rc<SettingsPanel> {
    let speed = parts.switches.speed.clone();
    let link = link_from(parts, &latest);
    SettingsPanel::new(SettingsPanelParams {
        island: Rc::new(link),
        settings,
        settings_file,
        data_events,
        latest,
        speed,
        table: test_prices(),
        machines,
    })
}

pub fn link_from(parts: IslandParts, latest: &Arc<Mutex<Option<IslandSnapshot>>>) -> IslandLink {
    IslandLink {
        island: parts.island,
        placed: parts.placed,
        switches: parts.switches,
        odometers: parts.odometers,
        clock: parts.clock,
        latest: Arc::clone(latest),
    }
}
