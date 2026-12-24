use std::rc::Rc;
use std::sync::{Arc, Mutex};

use magic_island_island::IslandSnapshot;
use slint::Weak;

use crate::IslandWindow;
use crate::drag::drag_in_progress;
use magic_island_protocol::Clock;

use super::{DisplaySwitches, ExpandedView, IslandOdometers};

#[must_use = "rows and share rings react only after `wire`"]
pub struct HoverFlip {
    pub island: Weak<IslandWindow>,
    pub latest: Arc<Mutex<Option<IslandSnapshot>>>,
    pub switches: DisplaySwitches,
    pub odometers: Rc<IslandOdometers>,
    pub clock: Clock,
}

impl HoverFlip {
    pub fn wire(self, island: &IslandWindow) {
        let flip = Rc::new(self);
        let shares = Rc::clone(&flip);
        island.on_shares_hover(move |hovered| shares.hovered(hovered));
        let rows = Rc::clone(&flip);
        island.on_row_hover(move |id, hovered| rows.row_hovered(&id, hovered));
        island.on_row_fold(move |id| flip.row_folded(&id));
    }

    pub fn hovered(&self, hovered: bool) {
        if !self.switches.note_shares_hover(hovered) {
            return;
        }
        if let Some((island, view)) = self.latest_view() {
            self.odometers.flip_expanded(&island, &view);
        }
    }

    pub fn row_hovered(&self, id: &str, hovered: bool) {
        if !self.switches.note_row_hover(id, hovered) {
            return;
        }
        if let Some((island, view)) = self.latest_view() {
            self.odometers.show_expanded(&island, &view);
        }
    }

    pub fn row_folded(&self, id: &str) {
        if drag_in_progress() {
            return;
        }
        self.switches.flip_fold(id);
        if let Some((island, view)) = self.latest_view() {
            self.odometers.show_expanded(&island, &view);
        }
    }

    fn latest_view(&self) -> Option<(IslandWindow, ExpandedView)> {
        let island = self.island.upgrade()?;
        let guard = self.latest.lock().ok()?;
        let view = self.switches.expanded(guard.as_ref()?, (self.clock)());
        Some((island, view))
    }
}
