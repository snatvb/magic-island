use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use chrono::{DateTime, Utc};
use magic_island_core::island::IslandSnapshot;
use magic_island_core::settings::{
    Choice, IslandSpeedMode, LimitRingMode, OuterRing, Settings, SharePeriod, ShareRings,
    ShareWindow, SpeedWindow, TimeMark,
};
use slint::SharedString;

use crate::RowView;
use crate::data::SpeedWindowSwitches;

use super::{
    CollapsedView, ExpandedView, RowOptions, collapsed_view, expanded_view_flipped, flipped_rings,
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
    pub rings: Arc<AtomicU8>,
    pub period: Arc<AtomicU8>,
    pub limit_ring: Arc<AtomicU8>,
    pub outer_ring: Arc<AtomicU8>,
    pub time_mark: Arc<AtomicU8>,
    pub speed: SpeedWindowSwitches,
    pub shares_flipped: Rc<Cell<bool>>,
    pub hovered_row: Rc<RefCell<Option<String>>>,
    pub(super) hold: Rc<RefCell<SpeedHold>>,
}

impl DisplaySwitches {
    pub fn from_settings(settings: &Settings, speed: SpeedWindowSwitches) -> DisplaySwitches {
        DisplaySwitches {
            rings: Arc::new(AtomicU8::new(settings.share_rings.index())),
            period: Arc::new(AtomicU8::new(settings.share_period.index())),
            limit_ring: Arc::new(AtomicU8::new(settings.limit_ring.index())),
            outer_ring: Arc::new(AtomicU8::new(settings.outer_ring.index())),
            time_mark: Arc::new(AtomicU8::new(settings.time_mark.index())),
            speed,
            shares_flipped: Rc::new(Cell::new(false)),
            hovered_row: Rc::new(RefCell::new(None)),
            hold: Rc::new(RefCell::new(SpeedHold::default())),
        }
    }

    fn speed_context(&self) -> SpeedContext {
        SpeedContext {
            shown: self.speed.shown(),
            mode: self.speed.mode(),
            island_window: self.speed.island(),
        }
    }

    fn row_speed_context(&self) -> RowSpeedContext {
        RowSpeedContext {
            shown: self.speed.shown(),
            row_window: self.speed.row(),
        }
    }

    pub fn collapsed(&self, snapshot: &IslandSnapshot) -> CollapsedView {
        let mode = LimitRingMode::from_index(self.limit_ring.load(Ordering::Relaxed));
        let outer = OuterRing::from_index(self.outer_ring.load(Ordering::Relaxed));
        let time_mark = TimeMark::from_index(self.time_mark.load(Ordering::Relaxed));
        let mut view = collapsed_view(
            snapshot,
            mode,
            outer,
            self.speed.shown(),
            self.speed.mode(),
            time_mark,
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
        if self.speed.share_window() == ShareWindow::Off {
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
        let rings = ShareRings::from_index(self.rings.load(Ordering::Relaxed));
        let period = SharePeriod::from_index(self.period.load(Ordering::Relaxed));
        let shown = if self.shares_flipped.get() {
            flipped_rings(rings)
        } else {
            rings
        };
        let hovered_row = self.hovered_row.borrow();
        let rows = RowOptions {
            show_speed: self.speed.shown(),
            share_window: self.speed.share_window(),
            hovered_row: hovered_row.as_deref(),
        };
        let mut view = expanded_view_flipped(snapshot, now, shown, rings, period, rows);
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
