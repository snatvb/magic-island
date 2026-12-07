use std::rc::Rc;
use std::sync::{Arc, Mutex};

use magic_island_core::island::IslandSnapshot;
use slint::Weak;

use crate::IslandWindow;
use crate::data::Clock;

use super::{DisplaySwitches, HoverZone, IslandOdometers};

pub struct HoverFlip {
    pub island: Weak<IslandWindow>,
    pub latest: Arc<Mutex<Option<IslandSnapshot>>>,
    pub switches: DisplaySwitches,
    pub odometers: Rc<IslandOdometers>,
    pub clock: Clock,
}

impl HoverFlip {
    pub fn hovered(&self, zone: HoverZone, hovered: bool) {
        if !self.switches.note_hover(zone, hovered) {
            return;
        }
        let Some(island) = self.island.upgrade() else {
            return;
        };
        let Ok(guard) = self.latest.lock() else {
            return;
        };
        let Some(snapshot) = guard.as_ref() else {
            return;
        };
        let view = self.switches.expanded(snapshot, (self.clock)());
        self.odometers.flip_expanded(&island, &view);
    }
}
