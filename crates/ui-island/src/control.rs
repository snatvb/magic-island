use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use magic_island_island::IslandSnapshot;
use magic_island_protocol::Clock;
use magic_island_settings::{GrokName, HiddenLimits, LimitPalette, Position, Settings};
use magic_island_ui_kit::island_control::IslandControl;
use slint::{ComponentHandle, SharedString, Weak};

use crate::bridge::{DisplaySwitches, IslandOdometers};
use crate::placement::{Placed, replace_from_settings};
use crate::{AppFont, IslandWindow, agent_look, island_size, ring_palette};

pub struct IslandLink {
    pub island: Weak<IslandWindow>,
    pub placed: Rc<Cell<Option<Placed>>>,
    pub switches: DisplaySwitches,
    pub odometers: Rc<IslandOdometers>,
    pub clock: Clock,
    pub latest: Arc<Mutex<Option<IslandSnapshot>>>,
}

impl IslandLink {
    fn latest_snapshot(&self) -> Option<IslandSnapshot> {
        self.latest.lock().ok().and_then(|guard| guard.clone())
    }
}

impl IslandControl for IslandLink {
    fn set_font_family(&self, family: SharedString) {
        if let Some(island) = self.island.upgrade() {
            island.global::<AppFont>().set_family(family);
        }
    }

    fn font_family(&self) -> Option<SharedString> {
        self.island
            .upgrade()
            .map(|island| island.global::<AppFont>().get_family())
    }

    fn apply_size(&self, settings: &Settings) {
        let Some(island) = self.island.upgrade() else {
            return;
        };
        let Some(scale) = island_size::apply(&island, settings) else {
            return;
        };
        replace_from_settings(&island, &self.placed, &settings.position, scale);
    }

    fn place(&self, position: &Position) {
        if let Some(island) = self.island.upgrade() {
            let scale = island.window().scale_factor() as f64;
            replace_from_settings(&island, &self.placed, position, scale);
        }
    }

    fn set_hidden_limits(&self, hidden: HiddenLimits) {
        *self.switches.hidden_limits.borrow_mut() = hidden;
    }

    fn redraw_collapsed(&self) {
        if let Some(island) = self.island.upgrade()
            && let Some(snapshot) = self.latest_snapshot()
        {
            self.odometers
                .show_collapsed(&island, &self.switches.collapsed(&snapshot));
        }
    }

    fn redraw_rings(&self) {
        if let Some(island) = self.island.upgrade()
            && let Some(snapshot) = self.latest_snapshot()
        {
            let now = (self.clock)();
            self.odometers
                .show_expanded(&island, &self.switches.expanded(&snapshot, now));
        }
    }

    fn apply_palette(&self, palette: &LimitPalette) {
        if let Some(island) = self.island.upgrade() {
            ring_palette::apply(&island, palette);
        }
    }

    fn apply_grok_name(&self, grok_name: GrokName) {
        if let Some(island) = self.island.upgrade() {
            agent_look::apply(&island, grok_name);
        }
    }
}
