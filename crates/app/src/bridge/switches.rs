use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use chrono::{DateTime, Utc};
use magic_island_core::island::IslandSnapshot;
use magic_island_core::settings::{
    HiddenLimits, ISLAND_SPEED_MODE, ISLAND_SPEED_WINDOW, IslandSpeedMode, LIMIT_RING, OUTER_RING,
    ROW_SPEED_WINDOW, SHARE_PERIOD, SHARE_RINGS, SHARE_WINDOW, ShareWindow, SpeedWindow, TIME_MARK,
};
use slint::SharedString;

use crate::RowView;
use crate::data::SpeedWindowSwitches;

use super::{
    CollapsedView, ExpandedView, RowOptions, collapsed_view, expanded_view_hiding, flipped_rings,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedContext {
    pub shown: bool,
    pub mode: IslandSpeedMode,
    pub island_window: SpeedWindow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowSpeedContext {
    pub shown: bool,
    pub row_window: SpeedWindow,
}

#[derive(Default)]
pub struct SpeedHold {
    island_context: Option<SpeedContext>,
    island: Option<String>,
    row_context: Option<RowSpeedContext>,
    rows: HashMap<(SharedString, SharedString), SharedString>,
}

impl SpeedHold {
    fn keep_island_context(&mut self, context: SpeedContext) {
        if self.island_context != Some(context) {
            self.island_context = Some(context);
            self.island = None;
        }
    }

    fn keep_row_context(&mut self, context: RowSpeedContext) {
        if self.row_context != Some(context) {
            self.row_context = Some(context);
            self.rows.clear();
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

    pub fn row_speeds(&mut self, rows: &[RowView], context: RowSpeedContext) -> Vec<SharedString> {
        self.keep_row_context(context);
        if !context.shown {
            return vec![SharedString::default(); rows.len()];
        }
        let keys: Vec<(SharedString, SharedString)> = rows
            .iter()
            .map(|row| (row.provider.clone(), row.id.clone()))
            .collect();
        self.rows.retain(|key, _| keys.contains(key));
        rows.iter()
            .zip(&keys)
            .map(|(row, key)| {
                if !row.running {
                    self.rows.remove(key);
                    return row.speed.clone();
                }
                if row.speed.is_empty() {
                    self.rows.get(key).cloned().unwrap_or_default()
                } else {
                    self.rows.insert(key.clone(), row.speed.clone());
                    row.speed.clone()
                }
            })
            .collect()
    }
}

#[derive(Clone)]
pub struct DisplaySwitches {
    pub speed: SpeedWindowSwitches,
    pub shares_flipped: Rc<Cell<bool>>,
    pub hovered_row: Rc<RefCell<Option<String>>>,
    pub hidden_limits: Rc<RefCell<HiddenLimits>>,
    pub(super) hold: Rc<RefCell<SpeedHold>>,
}

impl DisplaySwitches {
    pub fn new(speed: SpeedWindowSwitches) -> DisplaySwitches {
        DisplaySwitches {
            speed,
            shares_flipped: Rc::new(Cell::new(false)),
            hovered_row: Rc::new(RefCell::new(None)),
            hidden_limits: Rc::new(RefCell::new(HiddenLimits::default())),
            hold: Rc::new(RefCell::new(SpeedHold::default())),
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

    fn row_speed_context(&self) -> RowSpeedContext {
        RowSpeedContext {
            shown: self.speed.shown(),
            row_window: self.speed.choices().get(&ROW_SPEED_WINDOW),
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
        if self.speed.choices().get(&SHARE_WINDOW) == ShareWindow::Off {
            return false;
        }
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
        let rows = RowOptions {
            show_speed: self.speed.shown(),
            share_window: choices.get(&SHARE_WINDOW),
            hovered_row: hovered_row.as_deref(),
        };
        let hidden = self.hidden_limits.borrow();
        let mut view = expanded_view_hiding(snapshot, now, shown, rings, period, rows, &hidden);
        let speeds = self
            .hold
            .borrow_mut()
            .row_speeds(&view.rows, self.row_speed_context());
        for (row, speed) in view.rows.iter_mut().zip(speeds) {
            row.speed = speed;
        }
        view
    }

    pub fn views(
        &self,
        snapshot: &IslandSnapshot,
        now: DateTime<Utc>,
    ) -> (CollapsedView, ExpandedView) {
        (self.collapsed(snapshot), self.expanded(snapshot, now))
    }
}
