use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::rc::Rc;

use chrono::{DateTime, Utc};
use magic_island_island::IslandSnapshot;
use magic_island_protocol::SpeedWindowSwitches;
use magic_island_settings::{
    HiddenLimits, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING,
    MACHINES_IN_LIMITS, MACHINES_LOOK, OUTER_RING, ROW_SPEED_WINDOW, SHARE_PERIOD, SHARE_RINGS,
    SHARE_WINDOW, SpeedWindow, TIME_MARK,
};

use super::row_speeds::RowSpeeds;
use super::{
    CollapsedView, ExpandedView, Folds, LimitOptions, RowOptions, collapsed_view,
    expanded_view_hiding, flipped_rings,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedContext {
    pub shown: bool,
    pub mode: IslandSpeedMode,
    pub island_window: SpeedWindow,
}

#[derive(Default)]
pub struct SpeedHold {
    island_context: Option<SpeedContext>,
    island: Option<String>,
}

impl SpeedHold {
    fn keep_island_context(&mut self, context: SpeedContext) {
        if self.island_context != Some(context) {
            self.island_context = Some(context);
            self.island = None;
        }
    }

    pub fn island_speed(&mut self, view: &CollapsedView, context: SpeedContext) -> String {
        self.keep_island_context(context);
        if !context.shown || !view.running {
            self.island = None;
            return view.speed.clone();
        }
        if view.speed.is_empty() {
            self.island.clone().unwrap_or_default()
        } else {
            self.island = Some(view.speed.clone());
            view.speed.clone()
        }
    }
}

#[derive(Clone)]
pub struct DisplaySwitches {
    pub speed: SpeedWindowSwitches,
    pub shares_flipped: Rc<Cell<bool>>,
    pub hovered_row: Rc<RefCell<Option<String>>>,
    flipped_folds: Rc<RefCell<BTreeSet<String>>>,
    pub hidden_limits: Rc<RefCell<HiddenLimits>>,
    pub(super) hold: Rc<RefCell<SpeedHold>>,
    row_speeds: Rc<RefCell<RowSpeeds>>,
}

impl DisplaySwitches {
    pub fn new(speed: SpeedWindowSwitches) -> DisplaySwitches {
        DisplaySwitches {
            speed,
            shares_flipped: Rc::new(Cell::new(false)),
            hovered_row: Rc::new(RefCell::new(None)),
            flipped_folds: Rc::default(),
            hidden_limits: Rc::new(RefCell::new(HiddenLimits::default())),
            hold: Rc::new(RefCell::new(SpeedHold::default())),
            row_speeds: Rc::default(),
        }
    }

    fn speed_context(&self) -> SpeedContext {
        let choices = self.speed.choices();
        SpeedContext {
            shown: self.speed.shown(),
            mode: choices.get(&ISLAND_SPEED_MODE),
            island_window: choices.get(&ISLAND_SPEED_WINDOW),
        }
    }

    pub fn collapsed(&self, snapshot: &IslandSnapshot) -> CollapsedView {
        let choices = self.speed.choices();
        let mut view = collapsed_view(
            snapshot,
            choices.get(&LIMIT_RING),
            choices.get(&OUTER_RING),
            self.speed.shown(),
            choices.get(&ISLAND_SPEED_MODE),
            choices.get(&TIME_MARK),
        );
        view.speed = self
            .hold
            .borrow_mut()
            .island_speed(&view, self.speed_context());
        view
    }

    pub fn note_shares_hover(&self, hovered: bool) -> bool {
        if self.shares_flipped.get() == hovered {
            return false;
        }
        self.shares_flipped.set(hovered);
        true
    }

    pub fn note_row_hover(&self, id: &str, hovered: bool) -> bool {
        let mut shown = self.hovered_row.borrow_mut();
        let next = match (hovered, shown.as_deref()) {
            (true, _) => Some(id.to_string()),
            (false, Some(current)) if current == id => None,
            (false, _) => return false,
        };
        if *shown == next {
            return false;
        }
        *shown = next;
        true
    }

    pub fn flip_fold(&self, id: &str) {
        let mut flipped = self.flipped_folds.borrow_mut();
        if !flipped.remove(id) {
            flipped.insert(id.to_string());
        }
    }

    pub fn expanded(&self, snapshot: &IslandSnapshot, now: DateTime<Utc>) -> ExpandedView {
        let choices = self.speed.choices();
        let rings = choices.get(&SHARE_RINGS);
        let period = choices.get(&SHARE_PERIOD);
        let shown = if self.shares_flipped.get() {
            flipped_rings(rings)
        } else {
            rings
        };
        let hovered_row = self.hovered_row.borrow();
        let flipped_folds = self.flipped_folds.borrow();
        let rows = RowOptions {
            show_speed: self.speed.shown(),
            share_window: choices.get(&SHARE_WINDOW),
            look: choices.get(&MACHINES_LOOK),
            hovered_row: hovered_row.as_deref(),
            folds: Folds::flipped(&flipped_folds),
        };
        let hidden = self.hidden_limits.borrow();
        let limits = LimitOptions {
            hidden: &hidden,
            machines: choices.get(&MACHINES_IN_LIMITS),
        };
        let mut view = expanded_view_hiding(snapshot, now, shown, rings, period, rows, limits);
        let mut row_speeds = self.row_speeds.borrow_mut();
        row_speeds.remember(snapshot, self.shown_row_window());
        row_speeds.fill_silent(&mut view.rows);
        view
    }

    fn shown_row_window(&self) -> Option<SpeedWindow> {
        self.speed
            .shown()
            .then(|| self.speed.choices().get(&ROW_SPEED_WINDOW))
    }

    pub fn views(
        &self,
        snapshot: &IslandSnapshot,
        now: DateTime<Utc>,
    ) -> (CollapsedView, ExpandedView) {
        (self.collapsed(snapshot), self.expanded(snapshot, now))
    }
}
