use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use magic_island_domain::period::Period;
use magic_island_island::IslandSnapshot;
use magic_island_motion::Side;
use magic_island_pricing::money::format_usd;
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::odometer::OdometerModel;
use crate::{IslandWindow, LegendEntry, LimitTileView, MachineMark, RowView, ShareSlice};
use magic_island_ui_kit::ring::*;

mod collapsed;
mod expanded;
mod fold;
mod hover;
mod limit_groups;
mod limit_tiles;
mod rows;
mod share_flip;
mod shown_model;
mod switches;
pub use collapsed::*;
pub use expanded::*;
pub use fold::Folds;
pub use hover::*;
pub use limit_groups::*;
pub use limit_tiles::*;
pub use rows::*;
pub use switches::*;

use shown_model::ShownModel;

use share_flip::{FlipFrames, blend_sweeps, flip_frame};

const FLIP_TICK: Duration = Duration::from_millis(16);

type SliceRows = ShownModel<SliceView, ShareSlice>;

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
    share: OdometerModel,
}

#[derive(Default)]
struct FlipState {
    running: bool,
    started: Option<Instant>,
    model_from: Vec<f64>,
    model_to: Vec<f64>,
    model_current: Vec<f64>,
    model_colours: Vec<(u8, u8, u8)>,
    model_previous: Vec<(String, String)>,
    agent_from: Vec<f64>,
    agent_to: Vec<f64>,
    agent_current: Vec<f64>,
    agent_colours: Vec<(u8, u8, u8)>,
    agent_previous: Vec<(String, String)>,
    model_previous_total: String,
    agent_previous_total: String,
    timer: Rc<Timer>,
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
    flip: Rc<RefCell<FlipState>>,
    providers: ShownModel<String, SharedString>,
    machines: ShownModel<MachineMark, MachineMark>,
    limit_tiles: ShownModel<LimitTileView, LimitTileView>,
    model_slices: SliceRows,
    agent_slices: SliceRows,
    model_legend: ShownModel<LegendEntry, LegendEntry>,
    agent_legend: ShownModel<LegendEntry, LegendEntry>,
}

impl IslandOdometers {
    pub fn show_collapsed(&self, island: &IslandWindow, view: &CollapsedView) {
        self.bind(island);
        island.set_loading(false);
        island.set_running(view.running);
        island.set_speed(view.speed.as_str().into());
        if view.running {
            island.set_count(view.count);
            self.providers.sync(&view.providers, |provider| {
                SharedString::from(provider.as_str())
            });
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
        island.set_ring_mark_line(view.mark_line);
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
        island.set_rows_share_column(view.rows.iter().any(|row| !row.limit_share.is_empty()));
        island.set_rows_empty_text(view.empty_text.as_str().into());
        self.machines.sync(&view.machines, Clone::clone);
        let tiles = limit_tiles(&view.limits.groups);
        island.set_limit_lines(tile_lines(&tiles));
        island.set_limit_columns(tile_columns(&tiles));
        self.limit_tiles.sync(&tiles, Clone::clone);
        island.set_limits_reported(view.limits.reported);
        self.today.update(&view.today);
        self.week.update(&view.week);
        self.month.update(&view.month);
        island.set_shares_visible(view.shares_visible);
        island.set_model_total(view.model_total.as_str().into());
        island.set_agent_total(view.agent_total.as_str().into());
        island.set_share_legend_rows(view.share_legend_rows);
        if self.flip.borrow().running {
            let mut state = self.flip.borrow_mut();
            state.model_to = view.model_sweeps.clone();
            state.agent_to = view.agent_sweeps.clone();
            state.model_colours = legend_colours(&view.model_legend);
            state.agent_colours = legend_colours(&view.agent_legend);
            sync_legend(
                &self.model_legend,
                &view.model_legend,
                &state.model_previous,
            );
            sync_legend(
                &self.agent_legend,
                &view.agent_legend,
                &state.agent_previous,
            );
            return;
        }
        self.model_slices.sync(&view.model_slices, slint_slice);
        self.agent_slices.sync(&view.agent_slices, slint_slice);
        sync_legend(
            &self.model_legend,
            &view.model_legend,
            &current_texts(&view.model_legend),
        );
        sync_legend(
            &self.agent_legend,
            &view.agent_legend,
            &current_texts(&view.agent_legend),
        );
        island.set_model_previous_total(view.model_total.as_str().into());
        island.set_agent_previous_total(view.agent_total.as_str().into());
        let mut state = self.flip.borrow_mut();
        state.model_current = view.model_sweeps.clone();
        state.agent_current = view.agent_sweeps.clone();
    }

    pub fn flip_expanded(&self, island: &IslandWindow, view: &ExpandedView) {
        {
            let mut state = self.flip.borrow_mut();
            state.model_from = state.model_current.clone();
            state.agent_from = state.agent_current.clone();
            state.model_previous = shown_texts(&island.get_model_legend());
            state.agent_previous = shown_texts(&island.get_agent_legend());
            state.model_previous_total = island.get_model_total().to_string();
            state.agent_previous_total = island.get_agent_total().to_string();
            state.running = true;
            state.started = Some(Instant::now());
        }
        self.show_expanded(island, view);
        {
            let state = self.flip.borrow();
            island.set_model_previous_total(state.model_previous_total.as_str().into());
            island.set_agent_previous_total(state.agent_previous_total.as_str().into());
        }
        island.set_share_roll(0.0);
        let state = Rc::clone(&self.flip);
        let model_slices = self.model_slices.clone();
        let agent_slices = self.agent_slices.clone();
        let weak = island.as_weak();
        let timer = Rc::clone(&self.flip.borrow().timer);
        timer.start(TimerMode::Repeated, FLIP_TICK, move || {
            let Some(island) = weak.upgrade() else {
                state.borrow().timer.stop();
                return;
            };
            advance_flip(&state, &island, &model_slices, &agent_slices);
        });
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
        island.set_providers(self.providers.model());
        island.set_machines(self.machines.model());
        island.set_limit_tiles(self.limit_tiles.model());
        island.set_model_slices(self.model_slices.model());
        island.set_agent_slices(self.agent_slices.model());
        island.set_model_legend(self.model_legend.model());
        island.set_agent_legend(self.agent_legend.model());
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
                    share: OdometerModel::default(),
                },
            };
            held.cost.update(row.cost.as_str());
            held.speed.update(row.speed.as_str());
            held.share.update(row.limit_share.as_str());
            next.push(held);
        }
        for (index, (held, row)) in next.iter().zip(view.rows.iter()).enumerate() {
            let wanted = RowView {
                cost_glyphs: held.cost.glyphs(),
                speed_glyphs: held.speed.glyphs(),
                share_glyphs: held.share.glyphs(),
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

fn sync_legend(
    model: &ShownModel<LegendEntry, LegendEntry>,
    legend: &[LegendView],
    previous: &[(String, String)],
) {
    model.sync(&legend_entries(legend, previous), Clone::clone);
}

fn legend_entries(legend: &[LegendView], previous: &[(String, String)]) -> Vec<LegendEntry> {
    legend
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let (amount, percent) = previous.get(index).cloned().unwrap_or_default();
            slint_legend(entry, &amount, &percent)
        })
        .collect()
}

fn current_texts(legend: &[LegendView]) -> Vec<(String, String)> {
    legend
        .iter()
        .map(|entry| (entry.amount.clone(), entry.percent.clone()))
        .collect()
}

fn legend_colours(legend: &[LegendView]) -> Vec<(u8, u8, u8)> {
    legend.iter().map(|entry| entry.colour).collect()
}

fn shown_texts(model: &ModelRc<LegendEntry>) -> Vec<(String, String)> {
    (0..model.row_count())
        .map(|index| {
            model.row_data(index).map_or_else(
                || (String::new(), String::new()),
                |entry| (entry.amount.to_string(), entry.percent.to_string()),
            )
        })
        .collect()
}

fn advance_flip(
    state: &RefCell<FlipState>,
    island: &IslandWindow,
    model_slices: &SliceRows,
    agent_slices: &SliceRows,
) {
    let mut state = state.borrow_mut();
    if !state.running {
        return;
    }
    let Some(started) = state.started else {
        return;
    };
    let frames = FlipFrames {
        model_from: state.model_from.clone(),
        model_to: state.model_to.clone(),
        model_colours: state.model_colours.clone(),
        agent_from: state.agent_from.clone(),
        agent_to: state.agent_to.clone(),
        agent_colours: state.agent_colours.clone(),
    };
    let (model_frame, agent_frame, roll) = flip_frame(&frames, started.elapsed());
    let progress = f64::from(roll);
    state.model_current = blend_sweeps(&state.model_from, &state.model_to, progress);
    state.agent_current = blend_sweeps(&state.agent_from, &state.agent_to, progress);
    model_slices.sync(&model_frame, slint_slice);
    agent_slices.sync(&agent_frame, slint_slice);
    island.set_share_roll(roll);
    if roll >= 1.0 {
        state.running = false;
        state.timer.stop();
    }
}

pub fn needs_turn_tick(side: Side, snapshot: &IslandSnapshot) -> bool {
    let turn_runs = || snapshot.rows.iter().any(|row| row.running_since.is_some());
    let machine_is_gone = || {
        let mut machines = snapshot.machines.iter();
        machines.any(|machine| machine.gone_at.is_some())
    };
    side == Side::Expanded && (turn_runs() || machine_is_gone())
}

#[cfg(test)]
mod tests;
