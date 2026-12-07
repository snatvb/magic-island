use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use chrono::{DateTime, Utc};
use magic_island_core::island::IslandSnapshot;
use magic_island_core::money::format_usd;
use magic_island_core::motion::Side;
use magic_island_core::period::Period;
use magic_island_core::settings::{
    Choice, IslandSpeedMode, LimitRingMode, OuterRing, Settings, SharePeriod, ShareRings,
    SpeedWindow, TimeMark,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::data::SpeedWindowSwitches;
use crate::odometer::OdometerModel;
use crate::{IslandWindow, RowView};

mod collapsed;
mod expanded;
mod limit_groups;
mod ring;
pub use collapsed::*;
pub use expanded::*;
pub use limit_groups::*;
pub use ring::*;

pub const UNKNOWN_TOTAL: &str = "—";

pub fn usd_text(usd: Option<f64>) -> String {
    usd.map_or_else(|| UNKNOWN_TOTAL.to_string(), format_usd)
}

pub fn empty_rows_text(period: Period) -> &'static str {
    match period {
        Period::Today => "No sessions today",
        Period::Hours24 => "No sessions in the last 24 hours",
        Period::Days7 => "No sessions in the last 7 days",
        Period::Days30 => "No sessions in the last 30 days",
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct RowKey {
    provider: SharedString,
    id: SharedString,
    sub: bool,
}

fn row_key(row: &RowView) -> RowKey {
    RowKey {
        provider: row.provider.clone(),
        id: row.id.clone(),
        sub: row.sub,
    }
}

struct RowHeld {
    key: RowKey,
    cost: OdometerModel,
    speed: OdometerModel,
}

#[derive(Default)]
pub struct IslandOdometers {
    amount: OdometerModel,
    speed: OdometerModel,
    today: OdometerModel,
    week: OdometerModel,
    month: OdometerModel,
    rows: Rc<VecModel<RowView>>,
    held: RefCell<Vec<RowHeld>>,
    bound: Cell<bool>,
}

impl IslandOdometers {
    pub fn show_collapsed(&self, island: &IslandWindow, view: &CollapsedView) {
        self.bind(island);
        island.set_loading(false);
        island.set_running(view.running);
        island.set_speed(view.speed.as_str().into());
        if view.running {
            island.set_count(view.count);
            let providers: Vec<SharedString> = view
                .providers
                .iter()
                .map(|provider| SharedString::from(provider.as_str()))
                .collect();
            island.set_providers(ModelRc::from(Rc::new(VecModel::from(providers))));
        }
        island.set_ring_visible(view.ring_visible);
        island.set_ring_scale(island.window().scale_factor());
        island.set_ring_has_inner(view.has_inner);
        island.set_ring_known(view.outer_ring.is_some());
        if let Some(ring) = view.outer_ring {
            island.set_ring_left(ring.left_percent as f32);
            island.set_ring_tone(tone_index(ring.tone));
        }
        island.set_ring_inner_known(view.inner_ring.is_some());
        if let Some(ring) = view.inner_ring {
            island.set_ring_inner_left(ring.left_percent as f32);
            island.set_ring_inner_tone(tone_index(ring.tone));
        }
        island.set_ring_mark_known(view.outer_ring.and_then(|ring| ring.mark_percent).is_some());
        if let Some(percent) = view.outer_ring.and_then(|ring| ring.mark_percent) {
            island.set_ring_mark(percent as f32);
        }
        island.set_ring_inner_mark_known(
            view.inner_ring.and_then(|ring| ring.mark_percent).is_some(),
        );
        if let Some(percent) = view.inner_ring.and_then(|ring| ring.mark_percent) {
            island.set_ring_inner_mark(percent as f32);
        }
        self.amount.update(&view.amount);
        if !view.speed.is_empty() {
            self.speed.update(&format!("⚡ {}", view.speed));
        }
    }

    pub fn show_expanded(&self, island: &IslandWindow, view: &ExpandedView) {
        self.bind(island);
        self.sync_rows(view);
        island.set_rows_speed_column(view.rows.iter().any(|row| !row.speed.is_empty()));
        island.set_rows_empty_text(view.empty_text.as_str().into());
        island.set_limit_groups(model_of(&view.limits.groups, slint_group));
        self.today.update(&view.today);
        self.week.update(&view.week);
        self.month.update(&view.month);
        island.set_shares_visible(view.shares_visible);
        island.set_model_slices(model_of(&view.model_slices, slint_slice));
        island.set_model_legend(model_of(&view.model_legend, slint_legend));
        island.set_agent_slices(model_of(&view.agent_slices, slint_slice));
        island.set_agent_legend(model_of(&view.agent_legend, slint_legend));
        island.set_model_total(view.model_total.as_str().into());
        island.set_agent_total(view.agent_total.as_str().into());
        island.set_share_legend_rows(view.share_legend_rows);
    }

    fn bind(&self, island: &IslandWindow) {
        if self.bound.get() {
            return;
        }
        island.set_amount_glyphs(self.amount.glyphs());
        island.set_speed_glyphs(self.speed.glyphs());
        island.set_today_glyphs(self.today.glyphs());
        island.set_week_glyphs(self.week.glyphs());
        island.set_month_glyphs(self.month.glyphs());
        island.set_rows(ModelRc::from(self.rows.clone()));
        island.set_share_total_room(TOTAL_ROOM);
        self.bound.set(true);
    }

    fn sync_rows(&self, view: &ExpandedView) {
        let mut pool = self.held.borrow_mut().drain(..).collect::<Vec<RowHeld>>();
        let mut next = Vec::with_capacity(view.rows.len());
        for row in &view.rows {
            let key = row_key(row);
            let reclaimed = pool.iter().position(|held| held.key == key);
            let held = match reclaimed {
                Some(at) => pool.remove(at),
                None => RowHeld {
                    key,
                    cost: OdometerModel::default(),
                    speed: OdometerModel::default(),
                },
            };
            held.cost.update(row.cost.as_str());
            held.speed.update(row.speed.as_str());
            next.push(held);
        }
        for (index, (held, row)) in next.iter().zip(view.rows.iter()).enumerate() {
            let wanted = RowView {
                cost_glyphs: held.cost.glyphs(),
                speed_glyphs: held.speed.glyphs(),
                ..row.clone()
            };
            if let Some(shown) = self.rows.row_data(index) {
                if shown != wanted {
                    self.rows.set_row_data(index, wanted);
                }
            } else {
                self.rows.push(wanted);
            }
        }
        while self.rows.row_count() > next.len() {
            self.rows.remove(self.rows.row_count() - 1);
        }
        *self.held.borrow_mut() = next;
    }
}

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
    hold: Rc<RefCell<SpeedHold>>,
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

    pub fn expanded(&self, snapshot: &IslandSnapshot, now: DateTime<Utc>) -> ExpandedView {
        let rings = ShareRings::from_index(self.rings.load(Ordering::Relaxed));
        let period = SharePeriod::from_index(self.period.load(Ordering::Relaxed));
        let speed = self.speed.shown();
        let mut view = if self.shares_flipped.get() {
            expanded_view_flipped(snapshot, now, flipped_rings(rings), rings, period, speed)
        } else {
            expanded_view(snapshot, now, rings, period, speed)
        };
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

pub fn needs_turn_tick(side: Side, snapshot: &IslandSnapshot) -> bool {
    side == Side::Expanded && snapshot.rows.iter().any(|row| row.running_since.is_some())
}

#[cfg(test)]
mod tests;
