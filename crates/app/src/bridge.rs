use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use agent_island_core::island::{
    Collapsed, IslandSnapshot, LimitRing, LimitRings, SessionRow, Share,
};
use agent_island_core::limits::LimitKind;
use agent_island_core::money::format_usd;
use agent_island_core::motion::Side;
use agent_island_core::session::Provider;
use agent_island_core::settings::{
    Choice, IslandSpeedMode, LimitRingMode, OuterRing, Settings, SharePeriod, ShareRings,
    SpeedWindow, TimeMark,
};
use chrono::{DateTime, TimeDelta, Utc};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::data::SpeedWindowSwitches;
use crate::odometer::OdometerModel;
use crate::{BarView, IslandWindow, LegendEntry, RowView, ShareSlice};

#[derive(Debug, Clone, PartialEq)]
pub struct CollapsedView {
    pub running: bool,
    pub amount: String,
    pub speed: String,
    pub count: i32,
    pub providers: Vec<String>,
    pub ring_visible: bool,
    pub has_inner: bool,
    pub outer_ring: Option<RingView>,
    pub inner_ring: Option<RingView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingTone {
    Calm,
    Warning,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingView {
    pub left_percent: f64,
    pub tone: RingTone,
    pub mark_percent: Option<f64>,
}

pub(crate) const LOW_LEFT: f64 = 10.0;
const WARNING_LEFT: f64 = 30.0;

pub const UNKNOWN_TOTAL: &str = "—";

pub fn shown_left(used_percent: f64) -> f64 {
    (100.0 - used_percent).clamp(0.0, 100.0).round() + 0.0
}

pub fn ring_view(used_percent: f64) -> RingView {
    let left = shown_left(used_percent);
    let tone = if left <= LOW_LEFT {
        RingTone::Danger
    } else if left <= WARNING_LEFT {
        RingTone::Warning
    } else {
        RingTone::Calm
    };
    RingView {
        left_percent: (100.0 - used_percent).clamp(0.0, 100.0),
        tone,
        mark_percent: None,
    }
}

pub fn ring_marked(ring: &LimitRing) -> RingView {
    RingView {
        mark_percent: shown_mark(ring.time_left_percent),
        ..ring_view(ring.used_percent)
    }
}

fn shown_mark(time_left_percent: f64) -> Option<f64> {
    (0.0..100.0)
        .contains(&time_left_percent)
        .then_some(time_left_percent)
}

fn tone_index(tone: RingTone) -> i32 {
    match tone {
        RingTone::Calm => 0,
        RingTone::Warning => 1,
        RingTone::Danger => 2,
    }
}

pub fn provider_key(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "claude",
        Provider::OpenCode => "opencode",
    }
}

fn side_view(ring: &Option<LimitRing>) -> Option<RingView> {
    ring.as_ref().map(ring_marked)
}

fn rings_view(
    rings: &LimitRings,
    mode: LimitRingMode,
    outer: OuterRing,
) -> (bool, Option<RingView>, Option<RingView>) {
    match mode {
        LimitRingMode::Off => (false, None, None),
        LimitRingMode::Both => {
            let (outer_side, inner_side) = match outer {
                OuterRing::FiveHour => (&rings.five_hour, &rings.week),
                OuterRing::Week => (&rings.week, &rings.five_hour),
            };
            (true, side_view(outer_side), side_view(inner_side))
        }
        LimitRingMode::FiveHour => (false, side_view(&rings.five_hour), None),
        LimitRingMode::Week => (false, side_view(&rings.week), None),
        LimitRingMode::Fuller => (false, side_view(&rings.fuller), None),
    }
}

pub fn collapsed_view(
    snapshot: &IslandSnapshot,
    mode: LimitRingMode,
    outer: OuterRing,
    show_speed: bool,
    speed_mode: IslandSpeedMode,
    time_mark: TimeMark,
) -> CollapsedView {
    let (running, amount, count, providers) = match &snapshot.collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        } => (
            true,
            format_usd(*total_usd),
            *count as i32,
            providers
                .iter()
                .map(|provider| provider_key(*provider).to_string())
                .collect(),
        ),
        Collapsed::Idle { today_usd } => (false, format_usd(*today_usd), 0, Vec::new()),
    };
    let (has_inner, outer_ring, inner_ring) = rings_view(&snapshot.rings, mode, outer);
    let (outer_ring, inner_ring) = match time_mark {
        TimeMark::On => (outer_ring, inner_ring),
        TimeMark::Off => (
            outer_ring.map(|ring| RingView {
                mark_percent: None,
                ..ring
            }),
            inner_ring.map(|ring| RingView {
                mark_percent: None,
                ..ring
            }),
        ),
    };
    let shown_speed = match speed_mode {
        IslandSpeedMode::Throughput => snapshot.live_tokens_per_second,
        IslandSpeedMode::Combined => snapshot.combined,
    };
    let speed = match (running, show_speed, shown_speed) {
        (true, true, Some(speed)) => speed_amount(speed),
        _ => String::new(),
    };
    CollapsedView {
        running,
        amount,
        speed,
        count,
        providers,
        ring_visible: mode != LimitRingMode::Off,
        has_inner,
        outer_ring,
        inner_ring,
    }
}

const DEMO_RING_STEP: f64 = 12.5;

pub fn demo_view(step: u32) -> CollapsedView {
    let running = step.is_multiple_of(2);
    let used_percent = (f64::from(step) * DEMO_RING_STEP) % 100.0;
    CollapsedView {
        running,
        amount: "$46.18".to_string(),
        speed: if running {
            "240 t/s".to_string()
        } else {
            String::new()
        },
        count: if running { 2 } else { 0 },
        providers: if running {
            vec![provider_key(Provider::Claude).to_string()]
        } else {
            Vec::new()
        },
        ring_visible: true,
        has_inner: true,
        outer_ring: Some(RingView {
            mark_percent: Some(70.0),
            ..ring_view(used_percent)
        }),
        inner_ring: Some(RingView {
            mark_percent: Some(30.0),
            ..ring_view(45.0)
        }),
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
        island.set_hidden(view.hidden);
        island.set_bars(model_of(&view.bars, Clone::clone));
        self.today.update(&view.today);
        self.week.update(&view.week);
        self.month.update(&view.month);
        island.set_shares_visible(view.shares_visible);
        island.set_model_slices(model_of(&view.model_slices, slint_slice));
        island.set_model_legend(model_of(&view.model_legend, slint_legend));
        island.set_agent_slices(model_of(&view.agent_slices, slint_slice));
        island.set_agent_legend(model_of(&view.agent_legend, slint_legend));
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

    pub fn expanded(&self, snapshot: &IslandSnapshot, now: DateTime<Utc>) -> ExpandedView {
        let rings = ShareRings::from_index(self.rings.load(Ordering::Relaxed));
        let period = SharePeriod::from_index(self.period.load(Ordering::Relaxed));
        let mut view = expanded_view(snapshot, now, rings, period, self.speed.shown());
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

#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedView {
    pub rows: Vec<RowView>,
    pub hidden: i32,
    pub bars: Vec<BarView>,
    pub today: String,
    pub week: String,
    pub month: String,
    pub shares_visible: bool,
    pub model_slices: Vec<SliceView>,
    pub model_legend: Vec<LegendView>,
    pub agent_slices: Vec<SliceView>,
    pub agent_legend: Vec<LegendView>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SliceView {
    pub commands: String,
    pub colour: (u8, u8, u8),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegendView {
    pub label: String,
    pub amount: String,
    pub percent: String,
    pub colour: (u8, u8, u8),
}

const OUTER: f64 = 20.0;
const INNER: f64 = 13.0;
const OTHER_COLOUR: (u8, u8, u8) = (0x66, 0x66, 0x66);
const MODEL_COLOURS: [(u8, u8, u8); 4] = [
    (0xe0, 0x7a, 0x4f),
    (0x60, 0xa5, 0xfa),
    (0x34, 0xd3, 0x99),
    (0xa7, 0x8b, 0xfa),
];

fn agent_colour(label: &str) -> (u8, u8, u8) {
    match label {
        "OpenCode" => (0xdd, 0xdd, 0xdd),
        _ => (0xe0, 0x7a, 0x4f),
    }
}

fn coordinate(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn point(radius: f64, degrees: f64) -> (f64, f64) {
    let radians = degrees.to_radians();
    (
        OUTER + radius * radians.sin(),
        OUTER - radius * radians.cos(),
    )
}

fn sector_path(start: f64, end: f64) -> String {
    let (x0, y0) = point(OUTER, start);
    let (x1, y1) = point(OUTER, end);
    let (i0x, i0y) = point(INNER, start);
    let (i1x, i1y) = point(INNER, end);
    let large = if end - start > 180.0 { 1 } else { 0 };
    format!(
        "M {} {} A 20 20 0 {large} 1 {} {} L {} {} A 13 13 0 {large} 0 {} {} Z",
        coordinate(x0),
        coordinate(y0),
        coordinate(x1),
        coordinate(y1),
        coordinate(i1x),
        coordinate(i1y),
        coordinate(i0x),
        coordinate(i0y),
    )
}

fn full_ring_path() -> String {
    "M 20 0 A 20 20 0 1 1 20 40 A 20 20 0 1 1 20 0 M 20 7 A 13 13 0 1 0 20 33 A 13 13 0 1 0 20 7 Z"
        .to_string()
}

const FULL_RING_FROM: f64 = 359.99;

fn same_point(from: (f64, f64), to: (f64, f64)) -> bool {
    (coordinate(from.0), coordinate(from.1)) == (coordinate(to.0), coordinate(to.1))
}

fn slice_invisible(start: f64, sweep: f64) -> bool {
    same_point(point(OUTER, start), point(OUTER, start + sweep))
        && same_point(point(INNER, start), point(INNER, start + sweep))
}

#[derive(Clone, Copy, PartialEq)]
enum Measure {
    Money,
    Tokens,
}

struct Displayed {
    label: String,
    value: f64,
    amount: String,
    colour: (u8, u8, u8),
}

fn measure_value(share: &Share, measure: Measure) -> f64 {
    match measure {
        Measure::Money => share.usd,
        Measure::Tokens => share.tokens as f64,
    }
}

fn money_amount(usd: f64) -> String {
    if usd > 0.0 && usd < 0.005 {
        return "<$0.01".to_string();
    }
    let cents = (usd * 100.0).round();
    if cents < 1_000.0 {
        return format!("${:.2}", cents / 100.0);
    }
    format!("${:.0}", cents / 100.0)
}

pub(crate) fn speed_amount(speed: f64) -> String {
    if speed < 1_000.0 && speed.round() < 1_000.0 {
        return format!("{} t/s", speed.round());
    }
    let scaled = speed / 1_000.0;
    let tenths = (scaled * 10.0).round();
    if tenths >= 100.0 {
        format!("{:.0}k t/s", scaled.round())
    } else {
        format!("{:.1}k t/s", tenths / 10.0)
    }
}

pub(crate) fn token_amount(tokens: u64) -> String {
    if tokens < 1_000 {
        return format!("{tokens}");
    }
    let (scaled, suffix) = if tokens < 999_500 {
        (tokens as f64 / 1_000.0, 'k')
    } else if tokens < 999_500_000 {
        (tokens as f64 / 1_000_000.0, 'M')
    } else {
        (tokens as f64 / 1_000_000_000.0, 'B')
    };
    let tenths = (scaled * 10.0).round();
    if tenths >= 100.0 {
        format!("{:.0}{suffix}", scaled.round())
    } else {
        format!("{:.1}{suffix}", tenths / 10.0)
    }
}

fn amount_text(share_value: f64, measure: Measure) -> String {
    match measure {
        Measure::Money => money_amount(share_value),
        Measure::Tokens => token_amount(share_value as u64),
    }
}

fn ordered_shares(shares: &[Share], measure: Measure) -> Vec<&Share> {
    let mut ordered: Vec<&Share> = shares.iter().collect();
    if measure == Measure::Tokens {
        ordered.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.label.cmp(&b.label)));
    }
    ordered
}

fn displayed_entries(shares: &[&Share], measure: Measure, model: bool) -> Vec<Displayed> {
    let colour_at = |index: usize, label: &str| {
        if model {
            MODEL_COLOURS[index % MODEL_COLOURS.len()]
        } else {
            agent_colour(label)
        }
    };
    let shown = |share: &Share, index: usize| {
        let value = measure_value(share, measure);
        Displayed {
            label: share.label.clone(),
            value,
            amount: amount_text(value, measure),
            colour: colour_at(index, &share.label),
        }
    };
    let counted: Vec<&&Share> = shares
        .iter()
        .filter(|share| measure_value(share, measure) > 0.0)
        .collect();
    if counted.len() <= 4 {
        return counted
            .iter()
            .enumerate()
            .map(|(i, share)| shown(share, i))
            .collect();
    }
    let mut entries: Vec<Displayed> = counted
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, share)| shown(share, i))
        .collect();
    let merged: f64 = counted
        .iter()
        .skip(3)
        .map(|share| measure_value(share, measure))
        .sum();
    entries.push(Displayed {
        label: "Other".to_string(),
        value: merged,
        amount: amount_text(merged, measure),
        colour: OTHER_COLOUR,
    });
    entries
}

fn percent_of(value: f64, total: f64) -> String {
    let percent = value / total * 100.0;
    if percent < 1.0 {
        "<1%".to_string()
    } else {
        format!("{}%", percent.round())
    }
}

fn ring(shares: &[Share], model: bool, measure: Measure) -> (Vec<SliceView>, Vec<LegendView>) {
    let entries = displayed_entries(&ordered_shares(shares, measure), measure, model);
    let total: f64 = entries.iter().map(|entry| entry.value).sum();
    if total <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    let mut slices = Vec::new();
    let mut legend = Vec::new();
    let mut start = 0.0;
    for entry in &entries {
        let sweep = entry.value / total * 360.0;
        if sweep >= FULL_RING_FROM {
            slices.push(SliceView {
                commands: full_ring_path(),
                colour: entry.colour,
            });
        } else if !slice_invisible(start, sweep) {
            slices.push(SliceView {
                commands: sector_path(start, start + sweep),
                colour: entry.colour,
            });
        }
        legend.push(LegendView {
            label: entry.label.clone(),
            amount: entry.amount.clone(),
            percent: percent_of(entry.value, total),
            colour: entry.colour,
        });
        start += sweep;
    }
    (slices, legend)
}

pub fn format_turn(elapsed: TimeDelta) -> String {
    let seconds = elapsed.num_seconds().max(0);
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub fn format_reset(left: TimeDelta) -> String {
    if left <= TimeDelta::zero() {
        return "now".to_string();
    }
    let seconds = left.num_seconds();
    if seconds < 3600 {
        let started_minutes = (left.num_milliseconds() + 59_999) / 60_000;
        return format!("{started_minutes}m");
    }
    let hours = seconds / 3600;
    if hours < 24 {
        return format!("{hours}h {}m", (seconds % 3600) / 60);
    }
    format!("{}d {}h", hours / 24, hours % 24)
}

pub fn limit_label(kind: &LimitKind) -> &'static str {
    match kind {
        LimitKind::FiveHour => "5h",
        LimitKind::SevenDay | LimitKind::SevenDayModel(_) => "7d",
    }
}

const MAX_SUB_ROWS: usize = 3;

fn row_view(row: &SessionRow, sub: bool, now: DateTime<Utc>, show_speed: bool) -> RowView {
    let timer = row
        .running_since
        .map_or_else(String::new, |since| format_turn(now - since));
    RowView {
        id: row.id.as_str().into(),
        name: row.name.as_str().into(),
        model: row.model.as_str().into(),
        cost: format_usd(row.cost_usd).as_str().into(),
        speed: if show_speed {
            row.tokens_per_second
                .map_or_else(String::new, speed_amount)
                .as_str()
                .into()
        } else {
            SharedString::default()
        },
        timer: timer.as_str().into(),
        running: sub || row.running_since.is_some(),
        provider: provider_key(row.provider).into(),
        sub,
        cost_glyphs: ModelRc::default(),
        speed_glyphs: ModelRc::default(),
    }
}

pub fn bar_kind(kind: &LimitKind) -> i32 {
    match kind {
        LimitKind::FiveHour => 0,
        LimitKind::SevenDay => 1,
        LimitKind::SevenDayModel(_) => 2,
    }
}

pub fn expanded_view(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    rings: ShareRings,
    period: SharePeriod,
    show_speed: bool,
) -> ExpandedView {
    let mut rows: Vec<RowView> = Vec::new();
    for row in &snapshot.rows {
        rows.push(row_view(row, false, now, show_speed));
        rows.extend(
            row.children
                .iter()
                .take(MAX_SUB_ROWS)
                .map(|child| row_view(child, true, now, show_speed)),
        );
    }
    let bars = snapshot
        .bars
        .iter()
        .map(|bar| {
            let left = shown_left(100.0 - bar.remaining_percent);
            BarView {
                label: format!("Claude {}", limit_label(&bar.kind)).into(),
                left: format!("{left}% left").into(),
                kind: bar_kind(&bar.kind),
                low: left <= LOW_LEFT,
                remaining: bar.remaining_percent as f32,
                time_left: bar.time_left_percent as f32,
                resets: format_reset(bar.resets_at - now).as_str().into(),
            }
        })
        .collect();
    let (models, agents) = if rings == ShareRings::Off {
        (&Vec::new(), &Vec::new())
    } else {
        match period {
            SharePeriod::Today => (&snapshot.today_models, &snapshot.today_agents),
            SharePeriod::Week => (&snapshot.week_models, &snapshot.week_agents),
            SharePeriod::Month if snapshot.month_usd.is_some() => {
                (&snapshot.month_models, &snapshot.month_agents)
            }
            SharePeriod::Month => (&Vec::new(), &Vec::new()),
        }
    };
    let measure = match rings {
        ShareRings::Off | ShareRings::Money => Measure::Money,
        ShareRings::Tokens => Measure::Tokens,
    };
    let (model_slices, model_legend) = ring(models, true, measure);
    let (agent_slices, agent_legend) = ring(agents, false, measure);
    ExpandedView {
        rows,
        hidden: snapshot.hidden_rows as i32,
        bars,
        today: format_usd(snapshot.today_usd),
        week: format_usd(snapshot.week_usd),
        month: snapshot
            .month_usd
            .map_or_else(|| UNKNOWN_TOTAL.to_string(), format_usd),
        shares_visible: !model_slices.is_empty() || !agent_slices.is_empty(),
        model_slices,
        model_legend,
        agent_slices,
        agent_legend,
    }
}

fn slint_slice(slice: &SliceView) -> ShareSlice {
    ShareSlice {
        commands: slice.commands.as_str().into(),
        colour: slint::Color::from_rgb_u8(slice.colour.0, slice.colour.1, slice.colour.2),
    }
}

fn slint_legend(entry: &LegendView) -> LegendEntry {
    LegendEntry {
        label: entry.label.as_str().into(),
        amount: entry.amount.as_str().into(),
        percent: entry.percent.as_str().into(),
        colour: slint::Color::from_rgb_u8(entry.colour.0, entry.colour.1, entry.colour.2),
    }
}

fn model_of<T, U: Clone + 'static>(items: &[T], convert: impl Fn(&T) -> U) -> ModelRc<U> {
    ModelRc::from(Rc::new(VecModel::from(
        items.iter().map(convert).collect::<Vec<U>>(),
    )))
}

pub fn needs_turn_tick(side: Side, snapshot: &IslandSnapshot) -> bool {
    side == Side::Expanded && snapshot.rows.iter().any(|row| row.running_since.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OdometerGlyph;
    use crate::presence_driver::{presence_frame, presence_target};
    use agent_island_core::island::{LimitBar, LimitRing, LimitRings, SessionRow};
    use agent_island_core::limits::{LimitKind, PaceVerdict};
    use agent_island_core::settings::{Choice, LimitRingMode, OuterRing};
    use agent_island_core::spring::SpringValue;
    use std::collections::BTreeSet;
    use std::f64::consts::PI;
    use std::time::{Duration, Instant};

    fn show_collapsed(island: &IslandWindow, view: &CollapsedView) {
        IslandOdometers::default().show_collapsed(island, view);
    }

    fn show_expanded(island: &IslandWindow, view: &ExpandedView) {
        IslandOdometers::default().show_expanded(island, view);
    }

    fn snapshot(collapsed: Collapsed, rings: LimitRings) -> IslandSnapshot {
        IslandSnapshot {
            collapsed,
            live_tokens_per_second: None,
            combined: None,
            rows: Vec::new(),
            hidden_rows: 0,
            bars: Vec::new(),
            model_bars: Vec::new(),
            rings,
            today_usd: 0.0,
            week_usd: 0.0,
            month_usd: None,
            today_models: Vec::new(),
            today_agents: Vec::new(),
            week_models: Vec::new(),
            week_agents: Vec::new(),
            month_models: Vec::new(),
            month_agents: Vec::new(),
            unpriced_models: BTreeSet::new(),
            models_seen: BTreeSet::new(),
            reported_models: BTreeSet::new(),
        }
    }

    fn ring(used_percent: f64) -> LimitRing {
        LimitRing {
            kind: LimitKind::FiveHour,
            used_percent,
            time_left_percent: 100.0,
        }
    }

    fn week_ring(used_percent: f64) -> LimitRing {
        LimitRing {
            kind: LimitKind::SevenDay,
            used_percent,
            time_left_percent: 100.0,
        }
    }

    fn running(providers: Vec<Provider>, total_usd: f64, count: usize) -> Collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        }
    }

    #[test]
    fn a_running_snapshot_shows_marks_dollars_count_and_ring() {
        let snapshot = snapshot(
            running(vec![Provider::Claude], 29.994, 2),
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(ring(62.5)),
            },
        );
        assert_eq!(
            collapsed_view(
                &snapshot,
                LimitRingMode::Fuller,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On
            ),
            CollapsedView {
                running: true,
                amount: "$29.99".to_string(),
                speed: String::new(),
                count: 2,
                providers: vec!["claude".to_string()],
                ring_visible: true,
                has_inner: false,
                outer_ring: Some(RingView {
                    left_percent: 37.5,
                    tone: RingTone::Calm,
                    mark_percent: None
                }),
                inner_ring: None,
            }
        );
    }

    #[test]
    fn an_idle_snapshot_shows_todays_dollars_alone() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 214.73 }, LimitRings::default());
        assert_eq!(
            collapsed_view(
                &snapshot,
                LimitRingMode::Both,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On
            ),
            CollapsedView {
                running: false,
                amount: "$214.73".to_string(),
                speed: String::new(),
                count: 0,
                providers: Vec::new(),
                ring_visible: true,
                has_inner: true,
                outer_ring: None,
                inner_ring: None,
            }
        );
    }

    #[test]
    fn a_known_ring_at_zero_used_is_full() {
        let snapshot = snapshot(
            Collapsed::Idle { today_usd: 0.0 },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(ring(0.0)),
            },
        );
        assert_eq!(
            collapsed_view(
                &snapshot,
                LimitRingMode::Fuller,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On
            )
            .outer_ring,
            Some(RingView {
                left_percent: 100.0,
                tone: RingTone::Calm,
                mark_percent: None
            })
        );
    }

    fn ring_at(used_percent: f64) -> (f64, RingTone) {
        let view = ring_view(used_percent);
        (view.left_percent, view.tone)
    }

    fn two_windows() -> LimitRings {
        LimitRings {
            five_hour: Some(ring(96.0)),
            week: Some(week_ring(30.0)),
            fuller: Some(ring(96.0)),
        }
    }

    #[test]
    fn both_mode_draws_the_five_hour_outside_and_the_week_inside() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, two_windows());
        let view = collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(view.has_inner, "both mode must draw the inner ring too");
        assert_eq!(
            view.outer_ring,
            Some(RingView {
                left_percent: 4.0,
                tone: RingTone::Danger,
                mark_percent: None
            })
        );
        assert_eq!(
            view.inner_ring,
            Some(RingView {
                left_percent: 70.0,
                tone: RingTone::Calm,
                mark_percent: None
            })
        );
    }

    #[test]
    fn the_outer_ring_choice_moves_the_week_outside_and_the_five_hour_inside() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, two_windows());
        let view = collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::Week,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(
            view.outer_ring,
            Some(RingView {
                left_percent: 70.0,
                tone: RingTone::Calm,
                mark_percent: None
            })
        );
        assert_eq!(
            view.inner_ring,
            Some(RingView {
                left_percent: 4.0,
                tone: RingTone::Danger,
                mark_percent: None
            })
        );
    }

    #[test]
    fn each_single_mode_shows_only_its_own_window() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, two_windows());
        let five = collapsed_view(
            &snapshot,
            LimitRingMode::FiveHour,
            OuterRing::Week,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(!five.has_inner);
        assert_eq!(
            five.outer_ring,
            Some(RingView {
                left_percent: 4.0,
                tone: RingTone::Danger,
                mark_percent: None
            })
        );
        assert_eq!(five.inner_ring, None);
        let week = collapsed_view(
            &snapshot,
            LimitRingMode::Week,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(!week.has_inner);
        assert_eq!(
            week.outer_ring,
            Some(RingView {
                left_percent: 70.0,
                tone: RingTone::Calm,
                mark_percent: None
            })
        );
        assert_eq!(week.inner_ring, None);
        let fuller = collapsed_view(
            &snapshot,
            LimitRingMode::Fuller,
            OuterRing::Week,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(!fuller.has_inner);
        assert_eq!(
            fuller.outer_ring,
            Some(RingView {
                left_percent: 4.0,
                tone: RingTone::Danger,
                mark_percent: None
            })
        );
        assert_eq!(fuller.inner_ring, None);
    }

    #[test]
    fn off_mode_shows_no_ring_at_all() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, two_windows());
        let view = collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(!view.has_inner);
        assert_eq!(view.outer_ring, None);
        assert_eq!(view.inner_ring, None);
    }

    #[test]
    fn an_unknown_side_keeps_only_its_track() {
        let snapshot = snapshot(
            Collapsed::Idle { today_usd: 0.0 },
            LimitRings {
                five_hour: Some(ring(60.0)),
                week: None,
                fuller: Some(ring(60.0)),
            },
        );
        let view = collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(view.has_inner, "the unknown inner side must keep its track");
        assert_eq!(view.inner_ring, None);
        assert_eq!(
            view.outer_ring,
            Some(RingView {
                left_percent: 40.0,
                tone: RingTone::Calm,
                mark_percent: None
            })
        );
    }

    #[test]
    fn the_ring_shrinks_as_the_limit_is_used() {
        assert_eq!(ring_at(25.0), (75.0, RingTone::Calm));
        assert_eq!(ring_at(69.4), (100.0 - 69.4, RingTone::Calm));
    }

    #[test]
    fn the_ring_warns_from_seventy_percent_used() {
        assert_eq!(ring_at(70.0), (30.0, RingTone::Warning));
        assert_eq!(ring_at(89.4), (100.0 - 89.4, RingTone::Warning));
    }

    #[test]
    fn the_ring_turns_red_from_ninety_percent_used() {
        assert_eq!(ring_at(90.0), (10.0, RingTone::Danger));
        assert_eq!(ring_at(100.0), (0.0, RingTone::Danger));
    }

    #[test]
    fn an_overrun_limit_leaves_an_empty_ring() {
        assert_eq!(ring_at(130.0), (0.0, RingTone::Danger));
    }

    #[test]
    fn a_negative_reading_still_fills_the_ring_at_most_once() {
        assert_eq!(ring_at(-5.0), (100.0, RingTone::Calm));
    }

    #[test]
    fn shown_left_never_shows_a_negative_or_minus_zero() {
        assert_eq!(shown_left(100.4), 0.0);
        assert!(shown_left(100.4).is_sign_positive());
        assert_eq!(shown_left(130.0), 0.0);
        assert!(shown_left(130.0).is_sign_positive());
    }

    #[test]
    fn shown_left_shows_the_whole_percent_the_ring_is_drawn_at() {
        assert_eq!(shown_left(89.6), 10.0);
        assert_eq!(shown_left(89.4), 11.0);
        assert_eq!(shown_left(0.0), 100.0);
    }

    #[test]
    fn the_ring_turns_red_where_the_bar_says_ten_percent_left() {
        assert_eq!(ring_view(89.6).tone, RingTone::Danger);
        assert_eq!(ring_view(89.4).tone, RingTone::Warning);
    }

    #[test]
    fn the_ring_turns_amber_where_the_bar_says_thirty_percent_left() {
        assert_eq!(ring_view(69.6).tone, RingTone::Warning);
        assert_eq!(ring_view(69.4).tone, RingTone::Calm);
    }

    #[test]
    fn the_ring_tones_map_to_the_slint_colour_slots() {
        assert_eq!(tone_index(RingTone::Calm), 0);
        assert_eq!(tone_index(RingTone::Warning), 1);
        assert_eq!(tone_index(RingTone::Danger), 2);
    }

    #[test]
    fn the_demo_alternates_running_and_idle() {
        assert!(demo_view(0).running);
        assert_eq!(demo_view(0).providers, vec!["claude".to_string()]);
        assert_eq!(demo_view(0).count, 2);
        assert!(!demo_view(1).running);
        assert!(demo_view(1).providers.is_empty());
        assert_eq!(demo_view(1).count, 0);
    }

    #[test]
    fn the_demo_ring_empties_step_by_step_then_refills() {
        let left: Vec<f64> = (0..9)
            .filter_map(|step| demo_view(step).outer_ring.map(|ring| ring.left_percent))
            .collect();
        assert_eq!(
            left,
            vec![100.0, 87.5, 75.0, 62.5, 50.0, 37.5, 25.0, 12.5, 100.0]
        );
    }

    #[test]
    fn a_running_session_that_cost_nothing_still_counts() {
        let snapshot = snapshot(
            running(vec![Provider::Claude], 0.0, 1),
            LimitRings::default(),
        );
        let view = collapsed_view(
            &snapshot,
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(view.amount, "$0.00");
        assert_eq!(view.count, 1);
    }

    #[test]
    fn the_island_carries_the_live_speed_only_while_something_runs() {
        let mut live = snapshot(
            running(vec![Provider::Claude], 5.0, 1),
            LimitRings::default(),
        );
        live.live_tokens_per_second = Some(240.0);
        let view = collapsed_view(
            &live,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(view.speed, "240 t/s");
        let mut idle = snapshot(Collapsed::Idle { today_usd: 5.0 }, LimitRings::default());
        idle.live_tokens_per_second = Some(240.0);
        let view = collapsed_view(
            &idle,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(
            view.speed, "",
            "the island must stay as it was while nothing runs"
        );
    }

    #[test]
    fn the_speed_text_compacts_from_a_thousand_like_token_amounts() {
        let shown: Vec<String> = [999.0, 1_000.0, 1_200.0, 9_950.0]
            .into_iter()
            .map(speed_amount)
            .collect();
        assert_eq!(
            shown,
            ["999 t/s", "1.0k t/s", "1.2k t/s", "10k t/s"].map(String::from)
        );
    }

    #[test]
    fn show_collapsed_puts_the_speed_text_on_the_island() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let mut live = snapshot(
            running(vec![Provider::Claude], 1.0, 1),
            LimitRings::default(),
        );
        live.live_tokens_per_second = Some(98.4);
        show_collapsed(
            &island,
            &collapsed_view(
                &live,
                LimitRingMode::Off,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(640, 200);
        assert_eq!(island.get_speed().to_string(), "98 t/s");
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot(Collapsed::Idle { today_usd: 1.0 }, LimitRings::default()),
                LimitRingMode::Off,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        assert_eq!(island.get_speed().to_string(), "");
    }

    fn live_snapshot_with_row(speed: f64) -> IslandSnapshot {
        let mut snapshot = snapshot(
            running(vec![Provider::Claude], 1.0, 1),
            LimitRings::default(),
        );
        snapshot.live_tokens_per_second = Some(speed);
        let mut row = session_row(
            "agent-island",
            "qwen3.8-flash-next",
            1.0,
            Some(utc("2026-11-25T06:19:00Z")),
            Some(utc("2026-11-25T06:19:30Z")),
        );
        row.tokens_per_second = Some(speed);
        snapshot.rows = vec![row];
        snapshot
    }

    fn switches(
        rings: ShareRings,
        period: SharePeriod,
        mode: LimitRingMode,
        outer: OuterRing,
        show_speed: bool,
    ) -> DisplaySwitches {
        let speed = SpeedWindowSwitches::default();
        speed.set_shown(show_speed);
        DisplaySwitches {
            rings: Arc::new(AtomicU8::new(rings.index())),
            period: Arc::new(AtomicU8::new(period.index())),
            limit_ring: Arc::new(AtomicU8::new(mode.index())),
            outer_ring: Arc::new(AtomicU8::new(outer.index())),
            time_mark: Arc::new(AtomicU8::new(TimeMark::On.index())),
            speed,
            hold: Rc::new(RefCell::new(SpeedHold::default())),
        }
    }

    fn live_snapshot_with_two_numbers(throughput: f64, row_speed: f64) -> IslandSnapshot {
        let mut snapshot = live_snapshot_with_row(throughput);
        snapshot.rows[0].tokens_per_second = Some(row_speed);
        snapshot.combined = Some(row_speed);
        snapshot
    }

    #[test]
    fn the_collapsed_island_shows_the_chosen_speed_number() {
        let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
        let throughput = collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(throughput.speed, "240 t/s");
        let combined = collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Combined,
            TimeMark::On,
        );
        assert_eq!(combined.speed, "98 t/s");
        let mut without_sum = snapshot.clone();
        without_sum.combined = None;
        let no_sum = collapsed_view(
            &without_sum,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Combined,
            TimeMark::On,
        );
        assert_eq!(
            no_sum.speed, "",
            "Combined must not fall back to the throughput number"
        );
    }

    #[test]
    fn the_island_speed_switch_answers_for_the_collapsed_number() {
        let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
        let now = utc("2026-11-25T06:20:00Z");
        let switches = switches(
            ShareRings::Off,
            SharePeriod::Week,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
        );
        let (collapsed, _) = switches.views(&snapshot, now);
        assert_eq!(collapsed.speed, "240 t/s");
        switches.speed.set_mode(IslandSpeedMode::Combined);
        let (collapsed, _) = switches.views(&snapshot, now);
        assert_eq!(
            collapsed.speed, "98 t/s",
            "the island must show the sum the rows add to"
        );
    }

    #[test]
    fn the_island_speed_switch_starts_where_the_settings_file_said() {
        let settings = Settings {
            show_speed: true,
            island_speed_mode: IslandSpeedMode::Combined,
            ..Settings::default()
        };
        let switches = DisplaySwitches::from_settings(
            &settings,
            SpeedWindowSwitches::from_settings(&settings),
        );
        assert_eq!(switches.speed.mode(), IslandSpeedMode::Combined);
        let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
        let collapsed = switches.collapsed(&snapshot);
        assert_eq!(collapsed.speed, "98 t/s");
    }

    fn live_running_snapshot(speed: Option<f64>) -> IslandSnapshot {
        let mut live = snapshot(
            running(vec![Provider::Claude], 1.0, 1),
            LimitRings::default(),
        );
        live.live_tokens_per_second = speed;
        live
    }

    fn speed_switches() -> DisplaySwitches {
        switches(
            ShareRings::Off,
            SharePeriod::Week,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
        )
    }

    #[test]
    fn the_collapsed_speed_holds_its_last_number_while_the_run_goes_on() {
        let switches = speed_switches();
        let snapshot = live_running_snapshot(Some(240.0));
        assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
        let gap = live_running_snapshot(None);
        assert_eq!(
            switches.collapsed(&gap).speed,
            "240 t/s",
            "the speed vanished although the island kept running"
        );
    }

    #[test]
    fn the_end_of_a_run_drops_the_held_speed_and_the_next_run_starts_blank() {
        let switches = speed_switches();
        let measured = live_running_snapshot(Some(240.0));
        assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
        let gap = live_running_snapshot(None);
        assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
        let stopped = snapshot(Collapsed::Idle { today_usd: 1.0 }, LimitRings::default());
        assert_eq!(switches.collapsed(&stopped).speed, "");
        assert_eq!(
            switches.collapsed(&gap).speed,
            "",
            "the new run showed the number the old run left behind"
        );
    }

    #[test]
    fn a_speed_mode_change_drops_the_number_measured_the_other_way() {
        let switches = speed_switches();
        let snapshot = live_snapshot_with_two_numbers(240.0, 98.4);
        assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
        let mut gap = snapshot.clone();
        gap.live_tokens_per_second = None;
        gap.combined = None;
        assert_eq!(
            switches.collapsed(&gap).speed,
            "240 t/s",
            "the island blinked its speed out mid-run"
        );
        switches.speed.set_mode(IslandSpeedMode::Combined);
        assert_eq!(
            switches.collapsed(&gap).speed,
            "",
            "the new mode showed the number measured the old way"
        );
    }

    #[test]
    fn a_speed_window_change_drops_the_held_number() {
        let switches = speed_switches();
        let mut snapshot = live_running_snapshot(Some(240.0));
        assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
        snapshot.live_tokens_per_second = None;
        assert_eq!(switches.collapsed(&snapshot).speed, "240 t/s");
        switches.speed.set_island(SpeedWindow::S15);
        assert_eq!(
            switches.collapsed(&snapshot).speed,
            "",
            "the number measured over the old window survived the change"
        );
    }

    #[test]
    fn the_island_and_the_rows_hold_their_numbers_separately() {
        let switches = speed_switches();
        let now = utc("2026-11-25T06:20:00Z");
        let measured = live_snapshot_with_two_numbers(240.0, 98.4);
        let mut gap = measured.clone();
        gap.live_tokens_per_second = None;
        gap.rows[0].tokens_per_second = None;
        assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
        assert_eq!(switches.expanded(&measured, now).rows[0].speed, "98 t/s");
        assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
        assert_eq!(switches.expanded(&gap, now).rows[0].speed, "98 t/s");
        switches.speed.set_island(SpeedWindow::S15);
        assert_eq!(
            switches.collapsed(&gap).speed,
            "",
            "the number measured over the old island window survived the change"
        );
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "98 t/s",
            "the row lost its held speed when only the island's window changed"
        );
        assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
        switches.speed.set_row(SpeedWindow::S30);
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "",
            "the speed measured over the old row window survived the change"
        );
        assert_eq!(
            switches.collapsed(&gap).speed,
            "240 t/s",
            "the island lost its held number when only the row window changed"
        );
    }

    #[test]
    fn a_row_window_change_drops_the_speeds_measured_over_the_old_window() {
        let switches = speed_switches();
        let now = utc("2026-11-25T06:20:00Z");
        let mut fast = running_row("fast");
        fast.tokens_per_second = Some(120.0);
        let measured = snapshot_with_rows(vec![fast]);
        assert_eq!(switches.expanded(&measured, now).rows[0].speed, "120 t/s");
        let mut gap = measured.clone();
        gap.rows[0].tokens_per_second = None;
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "120 t/s",
            "the running row blinked its speed out"
        );
        switches.speed.set_row(SpeedWindow::S30);
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "",
            "the speed measured over the old row window survived the change"
        );
    }

    #[test]
    fn a_row_that_becomes_someones_sub_row_keeps_its_held_speed() {
        let switches = speed_switches();
        let now = utc("2026-11-25T06:20:00Z");
        let mut worker = running_row("worker");
        worker.tokens_per_second = Some(120.0);
        let own = snapshot_with_rows(vec![worker.clone()]);
        assert_eq!(switches.expanded(&own, now).rows[0].speed, "120 t/s");
        worker.tokens_per_second = None;
        let mut thread = running_row("thread");
        thread.children = vec![worker];
        let under = snapshot_with_rows(vec![thread]);
        let held = switches.expanded(&under, now);
        assert_eq!(held.rows.len(), 2, "the sub row did not appear");
        assert_eq!(held.rows[0].speed, "");
        assert_eq!(
            held.rows[1].speed, "120 t/s",
            "the row lost its held speed when the T3 link moved it under the thread"
        );
    }

    #[test]
    fn running_rows_hold_their_own_speeds_across_a_swap() {
        let switches = speed_switches();
        let now = utc("2026-11-25T06:20:00Z");
        let mut one = running_row("one");
        one.tokens_per_second = Some(120.0);
        let mut two = running_row("two");
        two.tokens_per_second = Some(50.0);
        let measured = snapshot_with_rows(vec![one, two]);
        let shown = switches.expanded(&measured, now);
        assert_eq!(shown.rows[0].speed, "120 t/s");
        assert_eq!(shown.rows[1].speed, "50 t/s");
        let mut quiet = measured.clone();
        for row in &mut quiet.rows {
            row.tokens_per_second = None;
        }
        let held = switches.expanded(&quiet, now);
        assert_eq!(
            held.rows[0].speed, "120 t/s",
            "the first row lost the speed it had measured"
        );
        assert_eq!(
            held.rows[1].speed, "50 t/s",
            "the second row lost the speed it had measured"
        );
        let mut swapped = quiet.clone();
        swapped.rows.reverse();
        let held = switches.expanded(&swapped, now);
        assert_eq!(
            held.rows[0].speed, "50 t/s",
            "the swapped rows exchanged their speeds"
        );
        assert_eq!(
            held.rows[1].speed, "120 t/s",
            "the swapped rows exchanged their speeds"
        );
    }

    #[test]
    fn a_row_that_stops_running_drops_its_held_speed() {
        let switches = speed_switches();
        let now = utc("2026-11-25T06:20:00Z");
        let mut fast = running_row("fast");
        fast.tokens_per_second = Some(120.0);
        let measured = snapshot_with_rows(vec![fast]);
        assert_eq!(switches.expanded(&measured, now).rows[0].speed, "120 t/s");
        let mut gap = measured.clone();
        gap.rows[0].tokens_per_second = None;
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "120 t/s",
            "the running row blinked its speed out"
        );
        let mut stopped = gap.clone();
        stopped.rows[0].running_since = None;
        assert_eq!(switches.expanded(&stopped, now).rows[0].speed, "");
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "",
            "the row showed the speed it had before it stopped"
        );
    }

    #[test]
    fn the_off_speed_switch_shows_and_holds_nothing() {
        let switches = speed_switches();
        let now = utc("2026-11-25T06:20:00Z");
        let measured = live_snapshot_with_two_numbers(240.0, 98.4);
        assert_eq!(switches.collapsed(&measured).speed, "240 t/s");
        assert_eq!(switches.expanded(&measured, now).rows[0].speed, "98 t/s");
        let mut gap = measured.clone();
        gap.live_tokens_per_second = None;
        gap.rows[0].tokens_per_second = None;
        assert_eq!(switches.collapsed(&gap).speed, "240 t/s");
        assert_eq!(switches.expanded(&gap, now).rows[0].speed, "98 t/s");
        switches.speed.set_shown(false);
        assert_eq!(switches.collapsed(&gap).speed, "");
        assert_eq!(switches.expanded(&gap, now).rows[0].speed, "");
        switches.speed.set_shown(true);
        assert_eq!(
            switches.collapsed(&gap).speed,
            "",
            "the switch held a number for the island while it was off"
        );
        assert_eq!(
            switches.expanded(&gap, now).rows[0].speed,
            "",
            "the switch held a number for the row while it was off"
        );
    }

    #[test]
    fn the_island_hides_the_speed_text_when_the_switch_is_off() {
        let snapshot = live_snapshot_with_row(240.0);
        let on = collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(on.speed, "240 t/s");
        let off = collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(off.speed, "", "an off switch must cost no words");
        assert_eq!(off.running, on.running);
        assert_eq!(off.amount, on.amount);
    }

    #[test]
    fn the_panel_rows_hide_the_speed_when_the_switch_is_off() {
        let snapshot = live_snapshot_with_row(98.4);
        let now = utc("2026-11-25T06:20:00Z");
        let on = expanded_view(&snapshot, now, ShareRings::Money, SharePeriod::Week, true);
        assert_eq!(on.rows[0].speed.to_string(), "98 t/s");
        let off = expanded_view(&snapshot, now, ShareRings::Money, SharePeriod::Week, false);
        assert_eq!(off.rows[0].speed.to_string(), "");
        assert_eq!(off.rows[0].cost, on.rows[0].cost);
    }

    #[test]
    fn an_off_speed_switch_leaves_the_running_island_as_narrow_as_an_island_without_speed() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let snapshot = live_snapshot_with_row(240.0);
        show_settled(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Off,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        let with_speed = island.get_island_width();
        show_settled(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Off,
                OuterRing::FiveHour,
                false,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        let off_width = island.get_island_width();
        assert!(
            with_speed > off_width,
            "the speed text costs no room even when it is shown: {with_speed} vs {off_width}"
        );
        let mut no_live = snapshot.clone();
        no_live.live_tokens_per_second = None;
        show_settled(
            &island,
            &collapsed_view(
                &no_live,
                LimitRingMode::Off,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        assert!(
            (island.get_island_width() - off_width).abs() < 0.01,
            "an off switch leaves {}px of padding: an island that never measured speed is \
             {}px wide",
            island.get_island_width() - off_width,
            island.get_island_width()
        );
    }

    #[test]
    fn the_collapsed_island_is_the_same_width_whatever_the_speed_shows() {
        let shown: Vec<(String, f32, f32)> = [
            "7 t/s", "42 t/s", "999 t/s", "9.9k t/s", "1.0k t/s", "10k t/s",
        ]
        .into_iter()
        .map(|speed| {
            let island = island_showing_speed(speed);
            (
                speed.to_string(),
                island.get_island_width(),
                island.get_speed_slot_width(),
            )
        })
        .collect();
        let first = &shown[0];
        assert!(first.2 > 0.0, "a shown speed takes room");
        for (speed, width, slot) in &shown {
            assert!(
                (width - first.1).abs() < 0.01,
                "\"{speed}\" changed the island's width: {width} vs {}",
                first.1
            );
            assert!(
                (slot - first.2).abs() < 0.01,
                "\"{speed}\" changed the speed slot: {slot} vs {}",
                first.2
            );
        }
    }

    #[test]
    fn a_three_digit_speed_sits_one_plain_gap_after_the_count() {
        let island = island_showing_speed("999 t/s");
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let width = ISLAND_W as usize;
        let from = island.get_amount_x().ceil() as usize;
        let to = island.get_ring_x().floor() as usize;
        let column_has = |x: usize, test: &dyn Fn(u8, u8, u8) -> bool| {
            (0..ISLAND_H as usize).any(|y| {
                let pixel = &buffer[y * width + x];
                test(pixel.r, pixel.g, pixel.b)
            })
        };
        let grey =
            |r: u8, g: u8, b: u8| r.max(g).max(b) > 90 && r.max(g).max(b) - r.min(g).min(b) < 24;
        let speed = |r: u8, _: u8, b: u8| {
            (b > 150 && b.saturating_sub(r) > 60) || (r > 150 && r.saturating_sub(b) > 100)
        };
        let speed_start = (from..to)
            .find(|x| column_has(*x, &speed))
            .expect("the speed is drawn between the amount and the ring");
        let count_end = (from..speed_start)
            .rev()
            .find(|x| column_has(*x, &grey))
            .expect("the count is drawn before the speed");
        let gap = speed_start - count_end - 1;
        assert!(
            gap <= 11,
            "\"×2\" and \"⚡ 999 t/s\" stand {gap}px apart: the speed slot reserves room no shown speed uses"
        );
    }

    #[test]
    fn the_amount_and_the_ring_stand_still_while_only_the_speed_changes() {
        let narrow = island_showing_speed("7 t/s");
        let amount_x = narrow.get_amount_x();
        let ring_x = narrow.get_ring_x();
        let wide = island_showing_speed("9.9k t/s");
        assert!(
            amount_x > 0.0 && ring_x > amount_x,
            "the island must draw the amount before the ring: {amount_x} vs {ring_x}"
        );
        assert!(
            (amount_x - wide.get_amount_x()).abs() < 0.01,
            "the amount slid while only the speed changed: {amount_x} vs {}",
            wide.get_amount_x()
        );
        assert!(
            (ring_x - wide.get_ring_x()).abs() < 0.01,
            "the ring slid while only the speed changed: {ring_x} vs {}",
            wide.get_ring_x()
        );
    }

    #[test]
    fn a_speed_that_goes_away_fades_its_slot_over_several_frames() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let odometers = IslandOdometers::default();
        odometers.show_collapsed(&island, &running_view_showing("240 t/s"));
        island.set_running_presence(1.0);
        island.set_speed_presence(1.0);
        settle_island();
        let full = island.get_speed_slot_width();
        let ink_full = speed_slot_ink(&island);
        assert!(ink_full > 0, "the shown speed paints no digits in the slot");
        let mut gone = running_view_showing("240 t/s");
        gone.speed.clear();
        odometers.show_collapsed(&island, &gone);
        let mut widths = Vec::new();
        let mut opacities = Vec::new();
        let mut inks = Vec::new();
        for step in presence_steps(1.0, 0.0) {
            island.set_speed_presence(step);
            crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
            widths.push(island.get_speed_slot_width());
            opacities.push(island.get_speed_slot_opacity());
            inks.push(speed_slot_ink(&island));
        }
        assert_eq!(widths.first().copied(), Some(full));
        assert_eq!(widths.last().copied(), Some(0.0), "the slot must end gone");
        let inside = widths
            .iter()
            .filter(|width| **width > 0.01 && **width < full - 0.01)
            .count();
        assert!(
            inside >= 3,
            "the slot collapsed in too few frames: {widths:?} of {full}"
        );
        let fall = widths
            .windows(2)
            .map(|pair| pair[0] - pair[1])
            .fold(0.0, f32::max);
        assert!(
            fall <= full * 0.6,
            "one frame closed {fall} of the {full} the slot held: {widths:?}"
        );
        assert!(
            opacities
                .iter()
                .any(|opacity| *opacity > 0.0 && *opacity < 1.0),
            "the slot never faded: {opacities:?}"
        );
        let peak_ink = inks.iter().copied().max().unwrap_or(0);
        assert!(
            peak_ink * 3 >= ink_full * 2,
            "the fading slot lost its last speed: the brightest frame painted \
             {peak_ink} of the {ink_full} lit pixels a shown speed costs"
        );
        assert_eq!(
            inks.last().copied(),
            Some(0),
            "the gone slot still paints digits"
        );
    }

    fn speed_slot_ink(island: &IslandWindow) -> usize {
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let left = island.get_island_x().floor() as usize;
        let right = (island.get_island_x() + island.get_island_width()).ceil() as usize;
        let top = island.get_island_y().floor() as usize;
        let bottom = (island.get_island_y() + island.get_island_height()).ceil() as usize;
        buffer
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                let x = index % ISLAND_W as usize;
                let y = index / ISLAND_W as usize;
                x >= left
                    && x < right
                    && y >= top
                    && y < bottom
                    && pixel.b > 80
                    && i16::from(pixel.b) - i16::from(pixel.r) > 40
                    && pixel.g > 60
            })
            .count()
    }

    #[test]
    fn twin_rows_keep_their_own_odometers_when_they_swap_places() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let odometers = IslandOdometers::default();
        let mut one = running_row("twin");
        one.id = "one".to_string();
        one.cost_usd = 1.0;
        let mut two = running_row("twin");
        two.id = "two".to_string();
        two.cost_usd = 9.0;
        odometers.show_expanded(
            &island,
            &expanded(vec![one.clone(), two.clone()], 0, Vec::new()),
        );
        settle_island();
        let one_before = odometers.row_cost_identity(0).expect("the first row");
        let two_before = odometers.row_cost_identity(1).expect("the second row");
        assert_ne!(one_before, two_before, "the twins share one odometer");
        odometers.show_expanded(&island, &expanded(vec![two, one], 0, Vec::new()));
        settle_island();
        assert_eq!(
            odometers.row_cost_identity(0),
            Some(two_before),
            "the swapped rows changed odometers instead of places"
        );
        assert_eq!(
            odometers.row_cost_identity(1),
            Some(one_before),
            "the swapped rows changed odometers instead of places"
        );
    }

    impl IslandOdometers {
        fn row_cost_identity(&self, index: usize) -> Option<ModelRc<OdometerGlyph>> {
            self.held.borrow().get(index).map(|row| row.cost.glyphs())
        }
    }

    #[test]
    fn a_speed_that_appears_grows_its_slot_over_several_frames() {
        let settled = island_showing_speed("240 t/s");
        let full = settled.get_island_width();
        let island = island_showing_speed("");
        let base = island.get_island_width();
        island.set_speed("240 t/s".into());
        let mut widths = Vec::new();
        for step in presence_steps(0.0, 1.0) {
            island.set_speed_presence(step);
            crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
            widths.push(island.get_island_width());
        }
        assert!(
            (widths[0] - base).abs() < 0.01,
            "the slot opened a room at once: {widths:?} from {base}"
        );
        assert!(
            (widths[widths.len() - 1] - full).abs() < 0.01,
            "the settled island is not the width the speed costs: {} vs {full}",
            widths[widths.len() - 1]
        );
        let inside = widths
            .iter()
            .filter(|width| **width > base + 0.01 && **width < full - 0.01)
            .count();
        assert!(
            inside >= 3,
            "the slot appeared in too few frames: {widths:?} between {base} and {full}"
        );
    }

    #[test]
    fn the_end_of_work_narrows_the_island_without_a_jump() {
        let island = island_showing_speed("240 t/s");
        island.set_running(false);
        island.set_speed("".into());
        let mut widths = Vec::new();
        let mut amounts = Vec::new();
        let mut rings = Vec::new();
        let mut words = Vec::new();
        for step in presence_steps(1.0, 0.0) {
            island.set_running_presence(step);
            island.set_speed_presence(step);
            crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
            widths.push(island.get_island_width());
            amounts.push(island.get_amount_x());
            rings.push(island.get_ring_x());
            words.push(island.get_speed_shown_text().to_string());
        }
        assert_no_jump("the island width", &widths);
        assert_no_jump("the amount", &amounts);
        assert_no_jump("the ring", &rings);
        assert!(
            words[..4].iter().all(|word| word == "⚡ 240 t/s"),
            "the speed went blank before the island finished narrowing: {words:?}"
        );
    }

    const MID_ROLL: Duration = Duration::from_millis(140);
    const SETTLE: Duration = Duration::from_millis(560);
    const REST_ISLAND_WIDTH: f32 = 210.0;
    const REST_SPEED_SLOT: f32 = 65.0;

    fn settle_island() {
        std::thread::sleep(SETTLE);
        slint::platform::update_timers_and_animations();
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
    }

    fn amount_view(amount: &str) -> CollapsedView {
        CollapsedView {
            running: false,
            amount: amount.to_string(),
            speed: String::new(),
            count: 0,
            providers: Vec::new(),
            ring_visible: false,
            has_inner: false,
            outer_ring: None,
            inner_ring: None,
        }
    }

    fn amount_cell(island: &IslandWindow, index: usize) -> Vec<u8> {
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let left = (island.get_amount_x() + index as f32 * island.get_amount_digit_width()).round()
            as usize;
        let right = (island.get_amount_x() + (index + 1) as f32 * island.get_amount_digit_width())
            .ceil() as usize;
        let top = island.get_amount_y().round() as usize;
        let bottom = top + island.get_amount_digit_height().ceil() as usize;
        let mut region = Vec::new();
        for y in top..bottom {
            for x in left..right {
                let pixel = buffer[y * ISLAND_W as usize + x];
                for byte in [pixel.r, pixel.g, pixel.b] {
                    region.push(byte);
                }
            }
        }
        region
    }

    fn row_cost_band(island: &IslandWindow, index: usize) -> Vec<u8> {
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let content_right =
            (island.get_island_x() + island.get_island_width() - 14.0).round() as usize;
        let top = (island.get_island_y() + 14.0 + index as f32 * 28.0).round() as usize;
        let mut band = Vec::new();
        for y in top..top + 22 {
            for x in content_right - 64..content_right {
                let pixel = buffer[y * ISLAND_W as usize + x];
                for byte in [pixel.r, pixel.g, pixel.b] {
                    band.push(byte);
                }
            }
        }
        band
    }

    #[test]
    fn the_collapsed_amount_rolls_its_changed_digit_and_holds_its_width() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let odometers = IslandOdometers::default();
        odometers.show_collapsed(&island, &amount_view("9999"));
        settle_island();
        let right_before = amount_cell(&island, 3);
        let left_before = amount_cell(&island, 0);
        let width_before = island.get_island_width();
        assert!(right_before.iter().any(|byte| *byte > 0));
        odometers.show_collapsed(&island, &amount_view("9998"));
        std::thread::sleep(MID_ROLL);
        slint::platform::update_timers_and_animations();
        let rolling = amount_cell(&island, 3);
        let width_mid = island.get_island_width();
        settle_island();
        let landed = amount_cell(&island, 3);
        let width_settled = island.get_island_width();
        let unchanged_after = amount_cell(&island, 0);
        let reference = IslandWindow::new().expect("reference island");
        let reference_odometers = IslandOdometers::default();
        reference_odometers.show_collapsed(&reference, &amount_view("9998"));
        settle_island();
        let target = amount_cell(&reference, 3);
        assert_ne!(right_before, target, "8 and 9 must not render alike");
        assert_ne!(rolling, right_before, "the changed digit never moved");
        assert_ne!(
            rolling, landed,
            "the changed digit jumped straight to the target"
        );
        assert_eq!(landed, target, "the drum did not land on 8");
        assert_eq!(
            unchanged_after, left_before,
            "an unchanged digit moved while its sibling rolled"
        );
        assert!(
            (width_mid - width_before).abs() < 0.01 && (width_settled - width_before).abs() < 0.01,
            "the island width jumped over the roll: {width_before}, {width_mid}, {width_settled}"
        );
    }

    #[test]
    fn the_collapsed_amount_sits_level_with_the_ring() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let odometers = IslandOdometers::default();
        odometers.show_collapsed(&island, &running_view_showing(""));
        island.set_running_presence(1.0);
        island.set_speed_presence(0.0);
        settle_island();
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let left = island.get_amount_x().floor() as usize;
        let right = (island.get_amount_x() + island.get_amount_digit_width() * 6.0).ceil() as usize;
        let white = |x: usize, y: usize| {
            let pixel = &buffer[y * ISLAND_W as usize + x];
            pixel.r > 200 && pixel.g > 200 && pixel.b > 200
        };
        let rows: Vec<usize> = (0..ISLAND_H as usize)
            .filter(|&y| (left..right).any(|x| white(x, y)))
            .collect();
        let first = *rows.first().expect("the amount paints nothing");
        let last = *rows.last().expect("the amount paints nothing");
        let centre = (first + last) as f32 / 2.0;
        let ring_centre = island.get_island_y() + island.get_collapsed_height() / 2.0;
        assert!(
            (centre - ring_centre).abs() <= 1.0,
            "the amount ink runs y {first}..{last} (centre {centre}) while the ring is centred \
             at y={ring_centre}"
        );
    }

    #[test]
    fn a_row_keeps_its_odometer_across_snapshots_and_a_new_row_shows_without_rolling() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let odometers = IslandOdometers::default();
        let first = expanded(vec![running_row("keep")], 0, Vec::new());
        odometers.show_expanded(&island, &first);
        settle_island();
        let identity_before = odometers
            .row_cost_identity(0)
            .expect("the first snapshot shows a row");
        let band_before = row_cost_band(&island, 0);
        assert!(band_before.iter().any(|byte| *byte > 0));
        let mut again = first.clone();
        again.rows[0].cost = "$1.23".into();
        again.rows.push(row_view(
            &running_row("extra"),
            false,
            utc("2026-11-25T06:20:00Z"),
            false,
        ));
        odometers.show_expanded(&island, &again);
        std::thread::sleep(MID_ROLL);
        slint::platform::update_timers_and_animations();
        let band_rolling = row_cost_band(&island, 0);
        let extra_rolling = row_cost_band(&island, 1);
        settle_island();
        let band_landed = row_cost_band(&island, 0);
        let extra_landed = row_cost_band(&island, 1);
        assert_eq!(
            odometers.row_cost_identity(0),
            Some(identity_before),
            "the row got a new odometer between snapshots"
        );
        assert_ne!(band_rolling, band_before, "the row's cost never moved");
        assert_ne!(
            band_rolling, band_landed,
            "the row's cost jumped to the target"
        );
        assert_eq!(
            extra_rolling, extra_landed,
            "a brand-new row rolled its numbers"
        );
        let reference = IslandWindow::new().expect("reference island");
        reference.set_expansion(1.0);
        let reference_odometers = IslandOdometers::default();
        reference_odometers.show_expanded(&reference, &again);
        settle_island();
        assert_eq!(
            row_cost_band(&reference, 0),
            band_landed,
            "the row's cost did not land on its new value"
        );
    }

    #[test]
    fn the_island_at_rest_keeps_the_reviewed_width_and_speed_slot() {
        let island = island_showing_speed("240 t/s");
        let width = island.get_island_width();
        let slot = island.get_speed_slot_width();
        assert!(
            (slot - REST_SPEED_SLOT).abs() < 0.01,
            "the speed slot left its reviewed {REST_SPEED_SLOT} px: {slot}"
        );
        assert!(
            (width - REST_ISLAND_WIDTH).abs() < 0.01,
            "the island's resting width moved off the reviewed {REST_ISLAND_WIDTH} px: {width}"
        );
    }

    fn island_showing_speed(speed: &str) -> IslandWindow {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        show_settled(&island, &running_view_showing(speed));
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        island
    }

    fn running_view_showing(speed: &str) -> CollapsedView {
        CollapsedView {
            running: true,
            amount: "$46.18".to_string(),
            speed: speed.to_string(),
            count: 2,
            providers: vec![provider_key(Provider::Claude).to_string()],
            ring_visible: true,
            has_inner: false,
            outer_ring: Some(ring_view(37.5)),
            inner_ring: None,
        }
    }

    fn show_settled(island: &IslandWindow, view: &CollapsedView) {
        show_collapsed(island, view);
        island.set_running_presence(presence_target(view.running));
        island.set_speed_presence(presence_target(!view.speed.is_empty()));
    }

    fn presence_steps(from: f32, to: f32) -> Vec<f32> {
        let start = Instant::now();
        let mut motion = SpringValue::new(from);
        motion.retarget(to, start);
        let mut steps = Vec::new();
        let mut elapsed = Duration::ZERO;
        loop {
            let (value, moves) = presence_frame(&mut motion, start + elapsed);
            steps.push(value);
            if moves {
                elapsed += PRESENCE_SAMPLE;
            } else {
                return steps;
            }
        }
    }

    fn assert_no_jump(name: &str, series: &[f32]) {
        let total = (series[series.len() - 1] - series[0]).abs();
        let widest = series
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0, f32::max);
        assert!(
            total < 0.01 || widest <= total * 0.4,
            "{name} moved {widest} in one frame of a {total} change: {series:?}"
        );
    }

    const PRESENCE_SAMPLE: Duration = Duration::from_millis(50);

    #[test]
    fn the_display_switches_answer_for_the_whole_view() {
        let mut snapshot = live_snapshot_with_row(240.0);
        let month = month_snapshot(&[("opus", 40.0)], &[("Claude", 40.0)]);
        snapshot.month_usd = month.month_usd;
        snapshot.month_models = month.month_models;
        snapshot.month_agents = month.month_agents;
        let now = utc("2026-11-25T06:20:00Z");
        let switches = switches(
            ShareRings::Off,
            SharePeriod::Month,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            false,
        );
        let (collapsed, expanded) = switches.views(&snapshot, now);
        assert_eq!(collapsed.speed, "");
        assert_eq!(expanded.rows[0].speed.to_string(), "");
        assert!(!expanded.shares_visible, "the off rings show nothing");
        switches.speed.set_shown(true);
        switches
            .rings
            .store(ShareRings::Money.index(), Ordering::Relaxed);
        let (collapsed, expanded) = switches.views(&snapshot, now);
        assert_eq!(collapsed.speed, "240 t/s");
        assert_eq!(expanded.rows[0].speed.to_string(), "240 t/s");
        assert!(expanded.shares_visible, "the money rings draw at once");
    }

    #[test]
    fn the_limit_ring_switches_answer_for_the_island() {
        let snapshot = snapshot(Collapsed::Idle { today_usd: 1.0 }, two_windows());
        let now = utc("2026-11-25T06:20:00Z");
        let five_outside = switches(
            ShareRings::Off,
            SharePeriod::Week,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            false,
        );
        let (collapsed, _) = five_outside.views(&snapshot, now);
        assert!(collapsed.ring_visible);
        assert!(collapsed.has_inner, "the both mode draws two rings");
        assert_eq!(
            ring_at(96.0),
            (
                collapsed.outer_ring.unwrap().left_percent,
                collapsed.outer_ring.unwrap().tone
            )
        );
        assert_eq!(
            ring_at(30.0),
            (
                collapsed.inner_ring.unwrap().left_percent,
                collapsed.inner_ring.unwrap().tone
            )
        );
        let week_outside = switches(
            ShareRings::Off,
            SharePeriod::Week,
            LimitRingMode::Both,
            OuterRing::Week,
            false,
        );
        let (collapsed, _) = week_outside.views(&snapshot, now);
        assert_eq!(
            ring_at(30.0),
            (
                collapsed.outer_ring.unwrap().left_percent,
                collapsed.outer_ring.unwrap().tone
            )
        );
        assert_eq!(
            ring_at(96.0),
            (
                collapsed.inner_ring.unwrap().left_percent,
                collapsed.inner_ring.unwrap().tone
            )
        );
        let off = switches(
            ShareRings::Off,
            SharePeriod::Week,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            false,
        );
        let (collapsed, _) = off.views(&snapshot, now);
        assert!(
            !collapsed.ring_visible,
            "the off switch hides the rings at once"
        );
    }

    #[test]
    fn the_display_switches_start_where_the_settings_file_said() {
        let settings = Settings {
            share_rings: ShareRings::Tokens,
            share_period: SharePeriod::Month,
            limit_ring: LimitRingMode::Fuller,
            outer_ring: OuterRing::Week,
            show_speed: true,
            ..Settings::default()
        };
        let switches = DisplaySwitches::from_settings(
            &settings,
            SpeedWindowSwitches::from_settings(&settings),
        );
        assert_eq!(
            switches.rings.load(Ordering::Relaxed),
            ShareRings::Tokens.index()
        );
        assert_eq!(
            switches.period.load(Ordering::Relaxed),
            SharePeriod::Month.index()
        );
        assert_eq!(
            switches.limit_ring.load(Ordering::Relaxed),
            LimitRingMode::Fuller.index()
        );
        assert_eq!(
            switches.outer_ring.load(Ordering::Relaxed),
            OuterRing::Week.index()
        );
        assert!(switches.speed.shown());
    }

    fn limits_of(five: Option<f64>, week: Option<f64>) -> LimitRings {
        let five = five.map(ring);
        let week = week.map(week_ring);
        let fuller = match (&five, &week) {
            (Some(a), Some(b)) if b.used_percent > a.used_percent => Some(b.clone()),
            (Some(a), _) => Some(a.clone()),
            (None, other) => other.clone(),
        };
        LimitRings {
            five_hour: five,
            week,
            fuller,
        }
    }

    const ISLAND_W: u32 = 640;
    const ISLAND_H: u32 = 200;

    fn ring_box(island: &IslandWindow, has_inner: bool) -> (usize, usize, usize) {
        let size = if has_inner { 22.0 } else { 18.0 };
        let centre_x = island.get_island_x() + island.get_island_width() - 10.0 - size / 2.0;
        let centre_y = island.get_island_y() + island.get_island_height() / 2.0;
        let left = (centre_x - size / 2.0 - 1.0).floor() as usize;
        let top = (centre_y - size / 2.0 - 1.0).floor() as usize;
        (left, top, size as usize + 2)
    }

    fn ring_box_hash(island: &IslandWindow, view: &CollapsedView) -> u64 {
        show_collapsed(island, view);
        island.set_ring_refreshing(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let (left, top, span) = ring_box(island, view.has_inner);
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for y in top..top + span {
            for x in left..left + span {
                let pixel = buffer[y * ISLAND_W as usize + x];
                for byte in [pixel.r, pixel.g, pixel.b] {
                    hash ^= byte as u64;
                    hash = hash.wrapping_mul(0x0100_0000_01b3);
                }
            }
        }
        hash
    }

    fn spinner_pixels_in_ring_box(island: &IslandWindow, has_inner: bool) -> usize {
        let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let (left, top, span) = ring_box(island, has_inner);
        buffer
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                let x = index % ISLAND_W as usize;
                let y = index / ISLAND_W as usize;
                x >= left
                    && x < left + span
                    && y >= top
                    && y < top + span
                    && pixel.r > 200
                    && pixel.g > 200
                    && pixel.b > 200
            })
            .count()
    }

    const REVIEWED_RING_HASHES: [u64; 6] = [
        9581221551128512695,
        12522216949780266969,
        103765878657306444,
        11067685004495260054,
        296230036905863138,
        15387453942751356160,
    ];

    #[test]
    fn the_island_rings_render_the_reviewed_pixels() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let cases = [
            (
                "both 5h danger week calm",
                limits_of(Some(96.0), Some(30.0)),
                LimitRingMode::Both,
                OuterRing::FiveHour,
            ),
            (
                "both 5h calm week warning",
                limits_of(Some(20.0), Some(80.0)),
                LimitRingMode::Both,
                OuterRing::FiveHour,
            ),
            (
                "both swapped",
                limits_of(Some(20.0), Some(80.0)),
                LimitRingMode::Both,
                OuterRing::Week,
            ),
            (
                "both inner unknown",
                limits_of(Some(40.0), None),
                LimitRingMode::Both,
                OuterRing::FiveHour,
            ),
            (
                "fuller",
                limits_of(Some(40.0), Some(80.0)),
                LimitRingMode::Fuller,
                OuterRing::FiveHour,
            ),
            (
                "week",
                limits_of(Some(40.0), Some(10.0)),
                LimitRingMode::Week,
                OuterRing::FiveHour,
            ),
        ];
        let mut found = Vec::new();
        for (label, rings, mode, outer) in cases {
            let snapshot = snapshot(Collapsed::Idle { today_usd: 1.0 }, rings);
            let view = collapsed_view(
                &snapshot,
                mode,
                outer,
                false,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            );
            found.push((label, ring_box_hash(&island, &view)));
        }
        eprintln!("k10 ring hashes: {found:?}");
        let changed: Vec<&str> = found
            .iter()
            .zip(REVIEWED_RING_HASHES)
            .filter(|(now, then)| now.1 != *then)
            .map(|(now, _)| now.0)
            .collect();
        assert!(
            changed.is_empty(),
            "the island ring render changed for {changed:?}"
        );
        let snapshot = snapshot(
            Collapsed::Idle { today_usd: 1.0 },
            limits_of(Some(40.0), Some(10.0)),
        );
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Both,
                OuterRing::FiveHour,
                false,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        island.set_ring_refreshing(true);
        let spinner = spinner_pixels_in_ring_box(&island, true);
        assert!(
            spinner > 0,
            "no spinner while refreshing with both limits known"
        );
    }

    fn ring_mark_view(time_left: f64) -> CollapsedView {
        let mut five = ring(50.0);
        five.time_left_percent = time_left;
        collapsed_view(
            &snapshot(
                Collapsed::Idle { today_usd: 1.0 },
                LimitRings {
                    five_hour: None,
                    week: None,
                    fuller: Some(five),
                },
            ),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        )
    }

    fn white_ring_angles(sample: &RingSample) -> Vec<f32> {
        sample
            .points()
            .iter()
            .filter(|point| {
                let pixel = sample.at(point);
                point.radius >= 6.0 && point.radius < 9.0 && pixel.r > 150 && pixel.b > 100
            })
            .map(|point| point.angle)
            .collect()
    }

    fn angle_distance(from: f32, to: f32) -> f32 {
        (from - to).abs().min(360.0 - (from - to).abs())
    }

    fn mark_render_view(mode: LimitRingMode) -> CollapsedView {
        let mut five = ring(60.0);
        five.time_left_percent = 25.0;
        let mut week = week_ring(20.0);
        week.time_left_percent = 90.0;
        collapsed_view(
            &snapshot(
                Collapsed::Idle { today_usd: 46.18 },
                LimitRings {
                    five_hour: Some(five.clone()),
                    week: Some(week),
                    fuller: Some(five),
                },
            ),
            mode,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        )
    }

    #[test]
    fn a_time_mark_inside_a_white_remaining_arc_cuts_a_dark_notch_into_it() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let mut five = ring(20.0);
        five.time_left_percent = 25.0;
        let view = collapsed_view(
            &snapshot(
                Collapsed::Idle { today_usd: 1.0 },
                LimitRings {
                    five_hour: None,
                    week: None,
                    fuller: Some(five),
                },
            ),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        for scale in [1.0f32, 1.25, 1.5] {
            let sample = ring_sample(&island, &view, scale, 0);
            let band: Vec<RingPoint> = sample
                .points()
                .into_iter()
                .filter(|point| point.radius >= 6.5 && point.radius < 8.5)
                .collect();
            let lit = |pixel: slint::Rgb8Pixel| pixel.r.max(pixel.g) > 150;
            let notch = band
                .iter()
                .filter(|point| angle_distance(point.angle, 270.0) <= 4.0)
                .any(|point| !lit(sample.at(point)));
            let arc_around = [250.0, 290.0].iter().all(|angle| {
                band.iter()
                    .filter(|point| angle_distance(point.angle, *angle) <= 3.0)
                    .any(|point| lit(sample.at(point)))
            });
            assert!(
                notch && arc_around,
                "at an under pace the mark must cut the arc at 270 degrees (scale {scale}): notch {notch}, arc {arc_around}"
            );
        }
    }

    #[test]
    fn a_time_mark_on_the_round_cap_of_a_white_arc_still_cuts_a_notch() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let mut five = ring(20.0);
        five.time_left_percent = 81.0;
        let view = collapsed_view(
            &snapshot(
                Collapsed::Idle { today_usd: 1.0 },
                LimitRings {
                    five_hour: None,
                    week: None,
                    fuller: Some(five),
                },
            ),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        for scale in [1.0f32, 1.5] {
            let sample = ring_sample(&island, &view, scale, 0);
            let notch = sample
                .points()
                .iter()
                .filter(|point| point.radius >= 6.5 && point.radius < 8.5)
                .filter(|point| angle_distance(point.angle, 68.4) <= 4.0)
                .any(|point| {
                    let pixel = sample.at(point);
                    pixel.r.max(pixel.g).max(pixel.b) < 20
                });
            assert!(
                notch,
                "a mark just past the end of the white arc sits on its round cap and must cut it (scale {scale})"
            );
        }
    }

    fn mark_peak_diff(used: f64, time_left: f64, tone: i32, has_inner: bool, scale: f32) -> i32 {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let view = |mark: TimeMark| {
            let mut five = ring(used);
            five.time_left_percent = time_left;
            let rings = if has_inner {
                let mut week = week_ring(used);
                week.time_left_percent = time_left;
                LimitRings {
                    five_hour: Some(five.clone()),
                    week: Some(week),
                    fuller: Some(five),
                }
            } else {
                LimitRings {
                    five_hour: None,
                    week: None,
                    fuller: Some(five),
                }
            };
            collapsed_view(
                &snapshot(Collapsed::Idle { today_usd: 1.0 }, rings),
                if has_inner {
                    LimitRingMode::Both
                } else {
                    LimitRingMode::Fuller
                },
                OuterRing::FiveHour,
                false,
                IslandSpeedMode::Throughput,
                mark,
            )
        };
        let marked = ring_sample(&island, &view(TimeMark::On), scale, tone);
        let bare = ring_sample(&island, &view(TimeMark::Off), scale, tone);
        let angle = (100.0 - time_left) as f32 / 100.0 * 360.0;
        let (low, high) = if has_inner { (4.0, 6.0) } else { (6.5, 8.5) };
        marked
            .points()
            .iter()
            .filter(|point| {
                point.radius >= low
                    && point.radius < high
                    && angle_distance(point.angle, angle) <= 6.0
            })
            .map(|point| {
                let a = marked.at(point);
                let b = bare.at(point);
                (i32::from(a.r) - i32::from(b.r))
                    .abs()
                    .max((i32::from(a.g) - i32::from(b.g)).abs())
                    .max((i32::from(a.b) - i32::from(b.b)).abs())
            })
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn the_time_mark_stays_visible_wherever_it_sits_on_the_track() {
        for scale in [1.0f32, 1.25, 1.5] {
            for tone in [0, 1, 2] {
                for has_inner in [false, true] {
                    for &(used, time_left) in &[
                        (80.0, 10.0),
                        (80.0, 20.0),
                        (80.0, 21.0),
                        (80.0, 22.0),
                        (80.0, 23.0),
                        (80.0, 24.0),
                        (80.0, 25.0),
                        (80.0, 30.0),
                        (60.0, 40.0),
                        (60.0, 45.0),
                        (60.0, 97.0),
                        (60.0, 98.0),
                        (60.0, 99.0),
                        (100.0, 1.0),
                        (100.0, 3.0),
                        (100.0, 5.0),
                        (0.0, 50.0),
                    ] {
                        let peak = mark_peak_diff(used, time_left, tone, has_inner, scale);
                        assert!(
                            peak >= 100,
                            "the mark over used {used} time left {time_left} at tone {tone} \
                             on the {} ring at scale {scale} differs from what is under it \
                             by only {peak} levels",
                            if has_inner { "inner" } else { "outer" },
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_time_mark_draws_a_white_tick_only_at_the_time_left_angle() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        for scale in [1.0f32, 1.25, 1.5] {
            for (time_left, angle) in [(75.0, 90.0), (60.0, 144.0), (25.0, 270.0)] {
                let sample = ring_sample(&island, &ring_mark_view(time_left), scale, 1);
                let angles = white_ring_angles(&sample);
                assert!(
                    angles
                        .iter()
                        .any(|found| angle_distance(*found, angle) <= 12.0),
                    "no white tick near {angle} degrees (time left {time_left}%, scale {scale}): {angles:?}"
                );
                let strays: Vec<f32> = angles
                    .iter()
                    .filter(|found| angle_distance(**found, angle) > 12.0)
                    .copied()
                    .collect();
                assert!(
                    strays.is_empty(),
                    "white pixels away from the mark at {angle} degrees (scale {scale}): {strays:?}"
                );
            }
            let mut five = ring(50.0);
            five.time_left_percent = 25.0;
            let off = collapsed_view(
                &snapshot(
                    Collapsed::Idle { today_usd: 1.0 },
                    LimitRings {
                        five_hour: None,
                        week: None,
                        fuller: Some(five),
                    },
                ),
                LimitRingMode::Fuller,
                OuterRing::FiveHour,
                false,
                IslandSpeedMode::Throughput,
                TimeMark::Off,
            );
            let sample = ring_sample(&island, &off, 1.0, 1);
            assert!(
                white_ring_angles(&sample).is_empty(),
                "the mark stayed in the island with the switch off"
            );
        }
    }

    #[test]
    fn the_time_mark_is_out_while_the_ring_is_refreshing() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let view = mark_render_view(LimitRingMode::Both);
        for refreshing in [false, true] {
            island
                .window()
                .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
            show_collapsed(&island, &view);
            island.set_ring_tone(1);
            island.set_ring_inner_tone(1);
            island.set_ring_refreshing(refreshing);
            let sample = render_ring(&island, &view, 1.0);
            let inner_ticks: Vec<f32> = sample
                .points()
                .iter()
                .filter(|point| {
                    let pixel = sample.at(point);
                    point.radius >= 4.2 && point.radius < 5.6 && pixel.r > 150 && pixel.b > 100
                })
                .map(|point| point.angle)
                .collect();
            if refreshing {
                assert!(
                    inner_ticks.is_empty(),
                    "the inner tick stayed on the ring while refreshing: {inner_ticks:?}"
                );
            } else {
                assert!(
                    inner_ticks
                        .iter()
                        .any(|found| angle_distance(*found, 36.0) <= 12.0),
                    "no inner tick near 36 degrees (week time left 90%): {inner_ticks:?}"
                );
            }
        }
    }

    #[test]
    fn the_ring_view_carries_the_time_mark_and_hides_it_when_time_is_unknown() {
        let mut five = ring(60.0);
        five.time_left_percent = 62.5;
        assert_eq!(
            ring_marked(&five),
            RingView {
                left_percent: 40.0,
                tone: RingTone::Calm,
                mark_percent: Some(62.5),
            }
        );
        assert_eq!(ring_marked(&ring(60.0)).mark_percent, None);
        let mut spent_time = ring(60.0);
        spent_time.time_left_percent = 0.0;
        assert_eq!(ring_marked(&spent_time).mark_percent, Some(0.0));
        let mut broken = ring(60.0);
        broken.time_left_percent = f64::NAN;
        assert_eq!(ring_marked(&broken).mark_percent, None);
    }

    #[test]
    fn the_time_mark_switch_clears_the_marks_of_both_ring_sides() {
        let mut five = ring(60.0);
        five.time_left_percent = 25.0;
        let mut week = week_ring(20.0);
        week.time_left_percent = 40.0;
        let snapshot = snapshot(
            Collapsed::Idle { today_usd: 1.0 },
            LimitRings {
                five_hour: Some(five),
                week: Some(week),
                fuller: None,
            },
        );
        let on = collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert_eq!(on.outer_ring.unwrap().mark_percent, Some(25.0));
        assert_eq!(on.inner_ring.unwrap().mark_percent, Some(40.0));
        let off = collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::Off,
        );
        assert_eq!(off.outer_ring.unwrap().mark_percent, None);
        assert_eq!(off.inner_ring.unwrap().mark_percent, None);
    }

    #[test]
    fn the_spinner_shows_while_the_first_limits_load() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
        for mode in [LimitRingMode::Both, LimitRingMode::Fuller] {
            show_collapsed(
                &island,
                &collapsed_view(
                    &snapshot,
                    mode,
                    OuterRing::FiveHour,
                    false,
                    IslandSpeedMode::Throughput,
                    TimeMark::On,
                ),
            );
            island.set_ring_refreshing(true);
            let found = spinner_pixels_in_ring_box(&island, mode == LimitRingMode::Both);
            assert!(
                found > 0,
                "no spinner while the first limits load in {mode:?}"
            );
        }
    }

    use slint::ComponentHandle;
    use slint::platform::WindowEvent;
    use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};

    const TRACK_R: f32 = 44.0;
    const OVERFLOW_LIMIT: usize = 16;
    const UNCOVERED_LIMIT: usize = 20;
    const MAX_EMPTY_SPEED_GAP: usize = 19;

    fn columns_with(
        buffer: &[slint::Rgb8Pixel],
        colour: (u8, u8, u8),
        tolerance: u8,
    ) -> Vec<usize> {
        (0..ISLAND_W as usize)
            .filter(|&x| {
                (0..ISLAND_H as usize).any(|y| {
                    let pixel = buffer[y * ISLAND_W as usize + x];
                    pixel.r.abs_diff(colour.0) <= tolerance
                        && pixel.g.abs_diff(colour.1) <= tolerance
                        && pixel.b.abs_diff(colour.2) <= tolerance
                })
            })
            .collect()
    }

    fn ring_start_in(buffer: &[slint::Rgb8Pixel]) -> usize {
        let track = columns_with(buffer, (0x2c, 0x2c, 0x2e), 0);
        (ISLAND_W as usize / 2..)
            .find(|&start| (start..start + 12).all(|x| track.contains(&x)))
            .expect("a ring track wide enough to measure")
    }

    struct RingSample {
        width: usize,
        scale: f32,
        centre: (f32, f32),
        pixels: Vec<slint::Rgb8Pixel>,
    }

    struct RingPoint {
        radius: f32,
        angle: f32,
        x: usize,
        y: usize,
    }

    impl RingSample {
        fn at(&self, point: &RingPoint) -> slint::Rgb8Pixel {
            self.pixels[point.y * self.width + point.x]
        }

        fn points(&self) -> Vec<RingPoint> {
            let (cx, cy) = self.centre;
            let span = (13.0 * self.scale).ceil() as i32;
            let (x0, y0) = (cx.floor() as i32 - span, cy.floor() as i32 - span);
            let mut points = Vec::new();
            for y in y0..y0 + 2 * span {
                for x in x0..x0 + 2 * span {
                    let dx = (x as f32 + 0.5 - cx) / self.scale;
                    let dy = (y as f32 + 0.5 - cy) / self.scale;
                    points.push(RingPoint {
                        radius: (dx * dx + dy * dy).sqrt(),
                        angle: dx.atan2(-dy).to_degrees().rem_euclid(360.0),
                        x: x as usize,
                        y: y as usize,
                    });
                }
            }
            points
        }

        fn box_pixels(&self) -> Vec<slint::Rgb8Pixel> {
            self.points().iter().map(|point| self.at(point)).collect()
        }
    }

    fn render_ring(island: &IslandWindow, view: &CollapsedView, scale: f32) -> RingSample {
        let width = (ISLAND_W as f32 * scale).ceil() as u32;
        let height = (ISLAND_H as f32 * scale).ceil() as u32;
        let pixels = crate::test_platform::render_last_window_to_buffer(width, height);
        let size = if view.has_inner { 22.0 } else { 18.0 };
        let centre = (
            (island.get_island_x() + island.get_island_width() - 10.0 - size / 2.0) * scale,
            (island.get_island_y() + island.get_island_height() / 2.0) * scale,
        );
        RingSample {
            width: width as usize,
            scale,
            centre,
            pixels,
        }
    }

    fn draw_ring(
        island: &IslandWindow,
        view: &CollapsedView,
        scale: f32,
        outer: Option<f32>,
        inner: Option<f32>,
        tone: i32,
        refreshing: bool,
    ) -> RingSample {
        island
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        show_collapsed(island, view);
        island.set_ring_known(outer.is_some());
        island.set_ring_left(outer.unwrap_or(0.0));
        island.set_ring_inner_known(inner.is_some());
        island.set_ring_inner_left(inner.unwrap_or(0.0));
        island.set_ring_tone(tone);
        island.set_ring_inner_tone(tone);
        island.set_ring_refreshing(refreshing);
        render_ring(island, view, scale)
    }

    fn ring_sample(
        island: &IslandWindow,
        view: &CollapsedView,
        scale: f32,
        tone: i32,
    ) -> RingSample {
        island
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        show_collapsed(island, view);
        island.set_ring_tone(tone);
        island.set_ring_inner_tone(tone);
        island.set_ring_refreshing(false);
        render_ring(island, view, scale)
    }

    fn ring_box_pixels(
        island: &IslandWindow,
        view: &CollapsedView,
        scale: f32,
        outer: Option<f32>,
        inner: Option<f32>,
    ) -> Vec<slint::Rgb8Pixel> {
        draw_ring(island, view, scale, outer, inner, 0, false).box_pixels()
    }

    fn arc_cover(arc: &RingSample, track: &RingSample, point: &RingPoint) -> f32 {
        let base = f32::from(track.at(point).r);
        ((f32::from(arc.at(point).r) - base) / (255.0 - base)).clamp(0.0, 1.0)
    }

    fn track_cover(track: &RingSample, point: &RingPoint) -> f32 {
        (f32::from(track.at(point).r) / TRACK_R).min(1.0)
    }

    fn arc_fit(arc: &RingSample, track: &RingSample, band: (f32, f32)) -> (usize, usize) {
        let (mut overflow, mut uncovered) = (0, 0);
        for point in arc.points() {
            if point.radius < band.0 - 1.0 || point.radius >= band.1 + 1.0 {
                continue;
            }
            if point.angle <= 105.0 || point.angle >= 345.0 {
                continue;
            }
            let a = arc_cover(arc, track, &point);
            let t = track_cover(track, &point);
            if a > 0.1 && t < 0.02 {
                overflow += 1;
            }
            if point.radius >= band.0 && point.radius < band.1 && t > 0.98 && a < 0.9 {
                uncovered += 1;
            }
        }
        (overflow, uncovered)
    }

    fn idle_view(mode: LimitRingMode, rings: LimitRings) -> CollapsedView {
        collapsed_view(
            &snapshot(Collapsed::Idle { today_usd: 1.0 }, rings),
            mode,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        )
    }

    #[test]
    fn arcs_stay_on_their_tracks_at_every_window_scale() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let mut report = Vec::new();
        for scale in [1.0f32, 1.25, 1.5] {
            let both_tracks = ring_sample(
                &island,
                &idle_view(LimitRingMode::Both, LimitRings::default()),
                scale,
                0,
            );
            let both_arcs = ring_sample(
                &island,
                &idle_view(LimitRingMode::Both, limits_of(Some(25.0), Some(25.0))),
                scale,
                2,
            );
            let single_tracks = ring_sample(
                &island,
                &idle_view(LimitRingMode::Fuller, LimitRings::default()),
                scale,
                0,
            );
            let single_arc = ring_sample(
                &island,
                &idle_view(LimitRingMode::Fuller, limits_of(Some(25.0), None)),
                scale,
                2,
            );
            for (label, arc, track, band) in [
                ("outer", &both_arcs, &both_tracks, (8.0, 11.0)),
                ("inner", &both_arcs, &both_tracks, (4.0, 7.0)),
                ("single", &single_arc, &single_tracks, (6.0, 9.0)),
            ] {
                let (overflow, uncovered) = arc_fit(arc, track, band);
                report.push((scale, label, overflow, uncovered));
            }
        }
        assert!(
            report
                .iter()
                .all(|(_, _, overflow, uncovered)| *overflow <= OVERFLOW_LIMIT
                    && *uncovered <= UNCOVERED_LIMIT),
            "arcs left their tracks (scale, ring, overflow, uncovered): {report:?}"
        );
    }

    #[test]
    fn a_ring_past_its_threshold_draws_exactly_like_a_full_ring() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let both = idle_view(LimitRingMode::Both, LimitRings::default());
        let single = idle_view(LimitRingMode::Fuller, LimitRings::default());
        let mut mismatched = Vec::new();
        for scale in [1.0f32, 1.25, 1.5] {
            for (label, outer, inner) in [
                ("outer", Some(95.0f32), None),
                ("inner", None, Some(91.4f32)),
            ] {
                let near = ring_box_pixels(&island, &both, scale, outer, inner);
                let full = ring_box_pixels(
                    &island,
                    &both,
                    scale,
                    outer.map(|_| 100.0),
                    inner.map(|_| 100.0),
                );
                if near != full {
                    let diffs = near.iter().zip(&full).filter(|(a, b)| a != b).count();
                    mismatched.push(format!("{label} at {scale}: {diffs} differing pixels"));
                }
            }
            let near = ring_box_pixels(&island, &single, scale, Some(93.7), None);
            let full = ring_box_pixels(&island, &single, scale, Some(100.0), None);
            if near != full {
                mismatched.push(format!("single at {scale}"));
            }
        }
        assert!(
            mismatched.is_empty(),
            "near-full rings unlike full ones: {mismatched:?}"
        );
    }

    #[test]
    fn a_full_outer_ring_never_covers_the_spinner() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let sample = draw_ring(
            &island,
            &idle_view(LimitRingMode::Both, LimitRings::default()),
            1.0,
            Some(100.0),
            None,
            2,
            true,
        );
        let red = sample
            .points()
            .iter()
            .filter(|point| point.radius >= 8.0 && point.radius < 11.0)
            .filter(|point| {
                let pixel = sample.at(point);
                pixel.r > 200 && pixel.g < 120
            })
            .count();
        assert_eq!(red, 0, "the full ring was drawn over the spinner");
    }

    #[test]
    fn an_empty_speed_block_leaves_no_gap_before_the_ring() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_running_presence(1.0);
        let snapshot = snapshot(
            running(vec![Provider::Claude], 2.0, 3),
            LimitRings::default(),
        );
        for show_speed in [true, false] {
            show_collapsed(
                &island,
                &collapsed_view(
                    &snapshot,
                    LimitRingMode::Both,
                    OuterRing::FiveHour,
                    show_speed,
                    IslandSpeedMode::Throughput,
                    TimeMark::On,
                ),
            );
            let buffer = crate::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
            let ring_start = ring_start_in(&buffer);
            let text_end = columns_with(&buffer, (0x98, 0x98, 0x9f), 12)
                .into_iter()
                .filter(|&x| x < ring_start)
                .max()
                .unwrap_or_default();
            let gap = ring_start - text_end;
            assert!(
                gap <= MAX_EMPTY_SPEED_GAP,
                "an empty speed block left a {gap}px gap before the ring with show_speed {show_speed}"
            );
        }
    }

    #[test]
    fn speed_that_rounds_up_to_a_thousand_is_written_in_k() {
        let shown: Vec<String> = [999.4, 999.5, 999.6]
            .into_iter()
            .map(speed_amount)
            .collect();
        assert_eq!(shown, ["999 t/s", "1.0k t/s", "1.0k t/s"].map(String::from));
    }

    #[test]
    fn provider_key_names_claude() {
        assert_eq!(provider_key(Provider::Claude), "claude");
    }

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn session_row(
        name: &str,
        model: &str,
        cost_usd: f64,
        running_since: Option<DateTime<Utc>>,
        last_activity: Option<DateTime<Utc>>,
    ) -> SessionRow {
        SessionRow {
            id: name.to_string(),
            provider: Provider::Claude,
            name: name.to_string(),
            model: model.to_string(),
            cost_usd,
            tokens_per_second: None,
            running_since,
            last_activity,
            children: Vec::new(),
        }
    }

    fn child_row(
        name: &str,
        cost_usd: f64,
        running_since: Option<&str>,
        last_activity: &str,
    ) -> SessionRow {
        SessionRow {
            id: name.to_string(),
            provider: Provider::OpenCode,
            name: name.to_string(),
            model: "qwen3.8-flash-next".to_string(),
            cost_usd,
            tokens_per_second: None,
            running_since: running_since.map(utc),
            last_activity: Some(utc(last_activity)),
            children: Vec::new(),
        }
    }

    fn limit_bar(
        kind: LimitKind,
        remaining_percent: f64,
        time_left_percent: f64,
        resets_at: &str,
    ) -> LimitBar {
        LimitBar {
            kind,
            remaining_percent,
            time_left_percent,
            verdict: PaceVerdict::OnTrack,
            resets_at: utc(resets_at),
        }
    }

    fn expanded(rows: Vec<SessionRow>, hidden_rows: usize, bars: Vec<LimitBar>) -> ExpandedView {
        let snapshot = IslandSnapshot {
            collapsed: Collapsed::Idle { today_usd: 0.0 },
            live_tokens_per_second: None,
            combined: None,
            rows,
            hidden_rows,
            bars,
            model_bars: Vec::new(),
            rings: LimitRings::default(),
            today_usd: 0.0,
            week_usd: 0.0,
            month_usd: None,
            today_models: Vec::new(),
            today_agents: Vec::new(),
            week_models: Vec::new(),
            week_agents: Vec::new(),
            month_models: Vec::new(),
            month_agents: Vec::new(),
            unpriced_models: BTreeSet::new(),
            models_seen: BTreeSet::new(),
            reported_models: BTreeSet::new(),
        };
        expanded_view(
            &snapshot,
            utc("2026-11-25T06:20:00Z"),
            ShareRings::Money,
            SharePeriod::Week,
            true,
        )
    }

    #[test]
    fn a_turn_at_or_before_now_shows_zeroed_minutes_and_seconds() {
        assert_eq!(format_turn(TimeDelta::seconds(-5)), "00:00");
        assert_eq!(format_turn(TimeDelta::zero()), "00:00");
    }

    #[test]
    fn a_turn_under_an_hour_shows_padded_minutes_and_seconds() {
        assert_eq!(format_turn(TimeDelta::seconds(59)), "00:59");
        assert_eq!(format_turn(TimeDelta::seconds(61)), "01:01");
        let almost = TimeDelta::minutes(59) + TimeDelta::seconds(59);
        assert_eq!(format_turn(almost), "59:59");
    }

    #[test]
    fn a_turn_from_an_hour_shows_hours_without_padding() {
        assert_eq!(format_turn(TimeDelta::hours(1)), "1:00:00");
        let offset = TimeDelta::hours(1) + TimeDelta::minutes(2) + TimeDelta::seconds(3);
        assert_eq!(format_turn(offset), "1:02:03");
        let long = TimeDelta::hours(12) + TimeDelta::seconds(5);
        assert_eq!(format_turn(long), "12:00:05");
    }

    #[test]
    fn a_reset_at_or_before_now_shows_now() {
        assert_eq!(format_reset(TimeDelta::seconds(-1)), "now");
        assert_eq!(format_reset(TimeDelta::zero()), "now");
    }

    #[test]
    fn minutes_left_round_up_to_the_whole_minute() {
        assert_eq!(format_reset(TimeDelta::seconds(30)), "1m");
        assert_eq!(format_reset(TimeDelta::seconds(60)), "1m");
        assert_eq!(format_reset(TimeDelta::seconds(61)), "2m");
        let almost = TimeDelta::minutes(59) + TimeDelta::seconds(59);
        assert_eq!(format_reset(almost), "60m");
    }

    #[test]
    fn under_a_second_left_is_still_one_started_minute() {
        assert_eq!(format_reset(TimeDelta::milliseconds(500)), "1m");
    }

    #[test]
    fn hours_left_show_minutes_rounded_down() {
        assert_eq!(format_reset(TimeDelta::hours(1)), "1h 0m");
        let offset = TimeDelta::hours(2) + TimeDelta::minutes(45) + TimeDelta::seconds(30);
        assert_eq!(format_reset(offset), "2h 45m");
        let almost = TimeDelta::hours(23) + TimeDelta::minutes(59) + TimeDelta::seconds(59);
        assert_eq!(format_reset(almost), "23h 59m");
    }

    #[test]
    fn a_day_or_more_shows_days_and_hours_rounded_down() {
        assert_eq!(format_reset(TimeDelta::hours(24)), "1d 0h");
        let long = TimeDelta::days(4) + TimeDelta::hours(18) + TimeDelta::minutes(59);
        assert_eq!(format_reset(long), "4d 18h");
    }

    #[test]
    fn limit_labels_name_the_windows_short() {
        assert_eq!(limit_label(&LimitKind::FiveHour), "5h");
        assert_eq!(limit_label(&LimitKind::SevenDay), "7d");
        assert_eq!(
            limit_label(&LimitKind::SevenDayModel("opus".to_string())),
            "7d"
        );
    }

    #[test]
    fn a_running_row_shows_name_model_dollars_and_the_turn_timer() {
        let running = session_row(
            "agent-island",
            "opus",
            29.994,
            Some(utc("2026-11-25T06:16:19Z")),
            Some(utc("2026-11-25T06:19:58Z")),
        );
        assert_eq!(
            expanded(vec![running], 0, Vec::new()).rows,
            vec![RowView {
                id: "agent-island".into(),
                name: "agent-island".into(),
                model: "opus".into(),
                cost: "$29.99".into(),
                speed: "".into(),
                timer: "03:41".into(),
                running: true,
                provider: "claude".into(),
                sub: false,
                ..Default::default()
            }]
        );
    }

    #[test]
    fn a_row_that_stopped_earlier_shows_no_timer_and_no_running_mark() {
        let idle = session_row(
            "old",
            "sonnet",
            1.0,
            None,
            Some(utc("2026-11-25T05:00:00Z")),
        );
        assert_eq!(
            expanded(vec![idle], 0, Vec::new()).rows,
            vec![RowView {
                id: "old".into(),
                name: "old".into(),
                model: "sonnet".into(),
                cost: "$1.00".into(),
                speed: "".into(),
                timer: "".into(),
                running: false,
                provider: "claude".into(),
                sub: false,
                ..Default::default()
            }]
        );
    }

    #[test]
    fn a_row_view_carries_the_provider_key_of_its_session() {
        let mut opencode = session_row(
            "oc",
            "qwen3.8-flash-next",
            1.0,
            None,
            Some(utc("2026-11-25T05:00:00Z")),
        );
        opencode.provider = Provider::OpenCode;
        let rows = expanded(vec![opencode], 0, Vec::new()).rows;
        assert_eq!(rows[0].provider, "opencode");
        let claude = session_row("cl", "opus", 1.0, None, Some(utc("2026-11-25T05:00:00Z")));
        let rows = expanded(vec![claude], 0, Vec::new()).rows;
        assert_eq!(rows[0].provider, "claude");
    }

    #[test]
    fn a_row_with_running_children_emits_sub_rows_after_it() {
        let mut thread = session_row(
            "thread",
            "opus",
            5.0,
            Some(utc("2026-11-25T06:16:19Z")),
            Some(utc("2026-11-25T06:19:58Z")),
        );
        thread.children = vec![
            child_row(
                "qwen one",
                2.0,
                Some("2026-11-25T06:18:19Z"),
                "2026-11-25T06:19:00Z",
            ),
            child_row(
                "qwen two",
                1.0,
                Some("2026-11-25T06:19:19Z"),
                "2026-11-25T06:19:58Z",
            ),
        ];
        assert_eq!(
            expanded(vec![thread], 0, Vec::new()).rows,
            vec![
                RowView {
                    id: "thread".into(),
                    name: "thread".into(),
                    model: "opus".into(),
                    cost: "$5.00".into(),
                    speed: "".into(),
                    timer: "03:41".into(),
                    running: true,
                    provider: "claude".into(),
                    sub: false,
                    ..Default::default()
                },
                RowView {
                    id: "qwen one".into(),
                    name: "qwen one".into(),
                    model: "qwen3.8-flash-next".into(),
                    cost: "$2.00".into(),
                    speed: "".into(),
                    timer: "01:41".into(),
                    running: true,
                    provider: "opencode".into(),
                    sub: true,
                    ..Default::default()
                },
                RowView {
                    id: "qwen two".into(),
                    name: "qwen two".into(),
                    model: "qwen3.8-flash-next".into(),
                    cost: "$1.00".into(),
                    speed: "".into(),
                    timer: "00:41".into(),
                    running: true,
                    provider: "opencode".into(),
                    sub: true,
                    ..Default::default()
                },
            ]
        );
    }

    #[test]
    fn only_the_first_three_children_get_a_sub_row() {
        let mut thread = session_row(
            "thread",
            "opus",
            5.0,
            Some(utc("2026-11-25T06:16:19Z")),
            Some(utc("2026-11-25T06:19:58Z")),
        );
        thread.children = (0..4)
            .map(|n| {
                child_row(
                    &format!("c{n}"),
                    1.0,
                    (n != 1).then_some("2026-11-25T06:19:19Z"),
                    "2026-11-25T06:19:58Z",
                )
            })
            .collect();
        let rows = expanded(vec![thread], 0, Vec::new()).rows;
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].name, "thread");
        assert!(!rows[0].sub);
        assert_eq!(
            rows[1..]
                .iter()
                .map(|view| view.name.to_string())
                .collect::<Vec<String>>(),
            vec!["c0".to_string(), "c1".to_string(), "c2".to_string()]
        );
        assert!(rows[1..].iter().all(|view| view.sub));
        assert_eq!(rows[2].timer, "");
        assert!(rows[2].running, "a sub row is always shown running");
    }

    #[test]
    fn a_row_without_children_emits_one_view_that_is_not_a_sub_row() {
        let rows = expanded(vec![running_row("thread")], 0, Vec::new()).rows;
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].sub);
    }

    #[test]
    fn a_row_without_speed_keeps_its_cost_in_the_cost_column_when_another_row_has_a_speed() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let mut fast = running_row("fast");
        fast.tokens_per_second = Some(131.0);
        let mut quiet = running_row("quiet");
        quiet.cost_usd = 0.17;
        let view = expanded(vec![fast, quiet], 0, Vec::new());
        assert_eq!(view.rows[1].speed, "");
        show_expanded(&island, &view);
        assert!(island.get_rows_speed_column());
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let content_right = island.get_island_x() + island.get_island_width() - 14.0;
        let band_left = (content_right - 48.0) as usize;
        let band_right = content_right as usize;
        let ink = (44..62)
            .flat_map(|y| (band_left..band_right).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let pixel = buffer[y * 640 + x];
                pixel.r > 0x60 && pixel.r.abs_diff(pixel.g) < 24 && pixel.g.abs_diff(pixel.b) < 24
            })
            .count();
        assert_eq!(
            ink, 0,
            "the second row has no speed, yet something is drawn in the speed column \
             [{band_left}, {band_right}): its cost slid right out of the cost column"
        );
    }

    #[test]
    fn a_running_row_draws_its_speed_inside_the_panel_next_to_a_long_elided_name() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let mut row = running_row(
            "agent-island-a-project-name-long-enough-that-it-can-only-fit-by-its-elided-head",
        );
        row.model = "claude-opus-5-5".to_string();
        row.cost_usd = 1234.567;
        row.tokens_per_second = Some(98.4);
        let view = expanded(vec![row], 0, Vec::new());
        assert_eq!(view.rows[0].speed, "98 t/s");
        show_expanded(&island, &view);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let content_right = island.get_island_x() + island.get_island_width() - 14.0;
        let band_left = (content_right - 52.0) as usize;
        let band_right = content_right as usize;
        let ink = (14..38)
            .flat_map(|y| (band_left..band_right).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let pixel = buffer[y * 640 + x];
                (0x80..0xc8).contains(&pixel.r)
                    && pixel.r.abs_diff(pixel.g) < 20
                    && pixel.g.abs_diff(pixel.b) < 20
            })
            .count();
        assert!(
            ink >= 8,
            "the speed column of the row drew no secondary ink in [{band_left}, {band_right}): \
             the row overflowed the {room}px panel or the speed is missing",
            room = island.get_island_width() - 28.0,
        );
    }

    #[test]
    fn hidden_rows_become_the_hidden_count() {
        assert_eq!(expanded(Vec::new(), 2, Vec::new()).hidden, 2);
    }

    #[test]
    fn a_bar_names_its_window_and_when_it_resets() {
        let bars = expanded(
            Vec::new(),
            0,
            vec![limit_bar(
                LimitKind::FiveHour,
                38.0,
                55.0,
                "2026-11-25T09:05:00Z",
            )],
        )
        .bars;
        assert_eq!(
            bars,
            vec![BarView {
                label: "Claude 5h".into(),
                left: "38% left".into(),
                kind: 0,
                low: false,
                remaining: 38.0,
                time_left: 55.0,
                resets: "2h 45m".into(),
            }]
        );
    }

    #[test]
    fn a_seven_day_bar_names_its_window_and_when_it_resets() {
        let bars = expanded(
            Vec::new(),
            0,
            vec![limit_bar(
                LimitKind::SevenDay,
                77.0,
                67.3,
                "2026-11-30T00:59:59Z",
            )],
        )
        .bars;
        assert_eq!(
            bars,
            vec![BarView {
                label: "Claude 7d".into(),
                left: "77% left".into(),
                kind: 1,
                low: false,
                remaining: 77.0,
                time_left: 67.3,
                resets: "4d 18h".into(),
            }]
        );
    }

    fn bar_marker_middle_is_dark(time_left: f64) -> bool {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let view = expanded(
            Vec::new(),
            0,
            vec![limit_bar(
                LimitKind::FiveHour,
                96.0,
                time_left,
                "2026-11-25T09:05:00Z",
            )],
        );
        show_expanded(&island, &view);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let orange = |pixel: &slint::Rgb8Pixel| {
            pixel.r > 200 && pixel.g > 100 && pixel.g < 190 && pixel.b < 90
        };
        let rows: Vec<usize> = (0..200)
            .filter(|y| (0..640).filter(|x| orange(&buffer[y * 640 + x])).count() > 100)
            .collect();
        let (top, bottom) = (rows[0], rows[rows.len() - 1]);
        let dark = |pixel: &slint::Rgb8Pixel| pixel.r.max(pixel.g).max(pixel.b) < 40;
        let border = (1..639)
            .find(|x| {
                dark(&buffer[(top + 1) * 640 + x])
                    && orange(&buffer[(top + 1) * 640 + x - 1])
                    && dark(&buffer[(bottom - 1) * 640 + x])
            })
            .expect("the time marker's dark edge on the bar");
        dark(&buffer[((top + bottom) / 2) * 640 + border])
    }

    #[test]
    fn the_bar_marker_steps_aside_where_the_text_is() {
        assert!(
            !bar_marker_middle_is_dark(92.0),
            "the marker crosses the '96% left' text: only stubs above and below the text may show"
        );
        assert!(
            bar_marker_middle_is_dark(50.0),
            "away from the text the marker runs the full height of the bar"
        );
        assert!(
            !bar_marker_middle_is_dark(9.0),
            "the marker at 9 % crosses the 'Claude 5h' label on the left: only stubs may show"
        );
    }

    fn bar_with_remaining(remaining: f64) -> BarView {
        expanded(
            Vec::new(),
            0,
            vec![limit_bar(
                LimitKind::FiveHour,
                remaining,
                50.0,
                "2026-11-25T09:05:00Z",
            )],
        )
        .bars
        .remove(0)
    }

    #[test]
    fn a_bar_names_what_is_left_in_whole_percent() {
        assert_eq!(bar_with_remaining(62.6).left, "63% left");
        assert_eq!(bar_with_remaining(0.0).left, "0% left");
    }

    #[test]
    fn an_overrun_bar_still_says_zero_percent_left() {
        assert_eq!(bar_with_remaining(-0.4).left, "0% left");
        assert_eq!(bar_with_remaining(-30.0).left, "0% left");
    }

    #[test]
    fn a_bar_turns_red_from_ten_percent_left() {
        assert!(!bar_with_remaining(10.6).low);
        assert!(bar_with_remaining(10.0).low);
        assert!(bar_with_remaining(0.0).low);
    }

    #[test]
    fn the_bar_label_and_its_colour_agree_on_the_rounded_value() {
        assert_eq!(bar_with_remaining(10.4).left, "10% left");
        assert!(bar_with_remaining(10.4).low);
        assert_eq!(bar_with_remaining(10.6).left, "11% left");
        assert!(!bar_with_remaining(10.6).low);
    }

    #[test]
    fn each_limit_window_has_its_own_colour_slot() {
        assert_eq!(bar_kind(&LimitKind::FiveHour), 0);
        assert_eq!(bar_kind(&LimitKind::SevenDay), 1);
        assert_eq!(bar_kind(&LimitKind::SevenDayModel("opus".to_string())), 2);
    }

    #[test]
    fn a_snapshot_without_rows_or_bars_expands_to_nothing() {
        let view = expanded(Vec::new(), 0, Vec::new());
        assert_eq!(view.rows, Vec::new());
        assert_eq!(view.bars, Vec::new());
        assert_eq!(view.hidden, 0);
    }

    #[test]
    fn the_today_and_week_totals_are_formatted_as_dollars() {
        let mut snapshot = snapshot(Collapsed::Idle { today_usd: 34.0 }, LimitRings::default());
        snapshot.today_usd = 34.0;
        snapshot.week_usd = 219.53;
        let view = expanded_view(
            &snapshot,
            utc("2026-11-25T06:20:00Z"),
            ShareRings::Money,
            SharePeriod::Week,
            true,
        );
        assert_eq!(view.today, "$34.00");
        assert_eq!(view.week, "$219.53");
    }

    #[test]
    fn the_footer_carries_three_totals_and_a_dash_while_the_month_is_unknown() {
        let mut snapshot = snapshot(Collapsed::Idle { today_usd: 34.0 }, LimitRings::default());
        snapshot.today_usd = 34.0;
        snapshot.week_usd = 219.53;
        let unknown = expanded_view(
            &snapshot,
            utc("2026-11-25T06:20:00Z"),
            ShareRings::Money,
            SharePeriod::Week,
            true,
        );
        assert_eq!(unknown.today, "$34.00");
        assert_eq!(unknown.week, "$219.53");
        assert_eq!(unknown.month, "—");
        snapshot.month_usd = Some(12345.674);
        let known = expanded_view(
            &snapshot,
            utc("2026-11-25T06:20:00Z"),
            ShareRings::Money,
            SharePeriod::Week,
            true,
        );
        assert_eq!(known.month, "$12345.67");
    }

    fn snapshot_with_rows(rows: Vec<SessionRow>) -> IslandSnapshot {
        let mut snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
        snapshot.rows = rows;
        snapshot
    }

    fn running_row(name: &str) -> SessionRow {
        session_row(
            name,
            "opus",
            1.0,
            Some(utc("2026-11-25T06:16:19Z")),
            Some(utc("2026-11-25T06:19:58Z")),
        )
    }

    fn idle_row(name: &str) -> SessionRow {
        session_row(name, "sonnet", 1.0, None, Some(utc("2026-11-25T05:00:00Z")))
    }

    #[test]
    fn an_expanded_island_with_a_running_row_needs_a_tick() {
        let snapshot = snapshot_with_rows(vec![running_row("agent-island")]);
        assert!(needs_turn_tick(Side::Expanded, &snapshot));
    }

    #[test]
    fn an_expanded_island_mixing_running_and_idle_rows_needs_a_tick() {
        let snapshot = snapshot_with_rows(vec![idle_row("old"), running_row("live")]);
        assert!(needs_turn_tick(Side::Expanded, &snapshot));
    }

    #[test]
    fn an_expanded_island_without_running_rows_needs_no_tick() {
        let snapshot = snapshot_with_rows(vec![idle_row("old"), idle_row("older")]);
        assert!(!needs_turn_tick(Side::Expanded, &snapshot));
    }

    #[test]
    fn an_expanded_island_without_rows_needs_no_tick() {
        let snapshot = snapshot_with_rows(Vec::new());
        assert!(!needs_turn_tick(Side::Expanded, &snapshot));
    }

    #[test]
    fn a_collapsed_island_with_a_running_row_needs_no_tick() {
        let snapshot = snapshot_with_rows(vec![running_row("agent-island")]);
        assert!(!needs_turn_tick(Side::Collapsed, &snapshot));
    }

    fn share_list(entries: &[(&str, f64)]) -> Vec<Share> {
        entries
            .iter()
            .map(|(label, usd)| Share {
                label: (*label).to_string(),
                usd: *usd,
                tokens: 0,
            })
            .collect()
    }

    fn token_share_list(entries: &[(&str, u64)]) -> Vec<Share> {
        entries
            .iter()
            .map(|(label, tokens)| Share {
                label: (*label).to_string(),
                usd: 0.0,
                tokens: *tokens,
            })
            .collect()
    }

    fn ring_snapshot(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandSnapshot {
        let mut snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
        snapshot.week_models = share_list(models);
        snapshot.week_agents = share_list(agents);
        snapshot
    }

    fn token_snapshot(models: &[(&str, u64)], agents: &[(&str, u64)]) -> IslandSnapshot {
        let mut snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
        snapshot.week_models = token_share_list(models);
        snapshot.week_agents = token_share_list(agents);
        snapshot
    }

    fn month_snapshot(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandSnapshot {
        let mut snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
        snapshot.month_usd = Some(models.iter().map(|(_, usd)| *usd).sum());
        snapshot.month_models = share_list(models);
        snapshot.month_agents = share_list(agents);
        snapshot
    }

    fn rings(snapshot: &IslandSnapshot, rings: ShareRings, period: SharePeriod) -> ExpandedView {
        expanded_view(snapshot, utc("2026-11-25T06:20:00Z"), rings, period, true)
    }

    #[test]
    fn six_models_keep_three_entries_and_merge_the_rest_into_other() {
        let snapshot = ring_snapshot(
            &[
                ("a", 50.0),
                ("b", 20.0),
                ("c", 10.0),
                ("d", 5.0),
                ("e", 3.0),
                ("f", 2.0),
            ],
            &[("Claude", 90.0)],
        );
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        let legend: Vec<&str> = view
            .model_legend
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(legend, ["a", "b", "c", "Other"]);
        assert_eq!(view.model_legend[3].percent, "11%");
        assert_eq!(view.model_legend[0].percent, "56%");
        assert_eq!(view.model_legend[1].percent, "22%");
        assert_eq!(view.model_slices.len(), 4);
        assert_eq!(view.model_slices[3].colour, OTHER_COLOUR);
        assert_eq!(view.model_slices[0].colour, MODEL_COLOURS[0]);
    }

    #[test]
    fn exactly_four_models_are_all_shown_with_the_palette_in_order() {
        let snapshot = ring_snapshot(
            &[("a", 40.0), ("b", 30.0), ("c", 20.0), ("d", 10.0)],
            &[("Claude", 60.0), ("OpenCode", 40.0)],
        );
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_legend.len(), 4);
        let colours: Vec<(u8, u8, u8)> =
            view.model_slices.iter().map(|slice| slice.colour).collect();
        assert_eq!(colours, MODEL_COLOURS.to_vec());
        let agents: Vec<&str> = view
            .agent_legend
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(agents, ["Claude", "OpenCode"]);
        assert_eq!(view.agent_slices[0].colour, (0xe0, 0x7a, 0x4f));
        assert_eq!(view.agent_slices[1].colour, (0xdd, 0xdd, 0xdd));
    }

    #[test]
    fn percents_round_and_a_share_below_one_percent_shows_below_one() {
        let snapshot = ring_snapshot(&[("third", 2.0), ("two_thirds", 1.0)], &[("Claude", 1.0)]);
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_legend[0].percent, "67%");
        assert_eq!(view.model_legend[1].percent, "33%");
        let tiny = ring_snapshot(
            &[("big", 99.95), ("small", 0.03), ("smaller", 0.02)],
            &[("Claude", 100.0)],
        );
        let view = rings(&tiny, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_legend[0].percent, "100%");
        assert_eq!(view.model_legend[1].percent, "<1%");
        assert_eq!(view.model_legend[2].percent, "<1%");
    }

    #[test]
    fn a_single_share_rings_as_one_full_ring_path() {
        let snapshot = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_slices.len(), 1);
        let commands = &view.model_slices[0].commands;
        assert!(commands.starts_with('M'), "{commands}");
        assert!(commands.ends_with('Z'), "{commands}");
        assert!(commands.contains("A 20 20 0 1 1 20 40"), "{commands}");
        assert!(commands.contains("A 13 13 0 1 0 20 33"), "{commands}");
        assert_eq!(view.model_legend[0].percent, "100%");
    }

    #[test]
    fn slice_paths_open_at_twelve_oclock_and_close() {
        let snapshot = ring_snapshot(&[("big", 60.0), ("small", 40.0)], &[("Claude", 100.0)]);
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_slices.len(), 2);
        for slice in &view.model_slices {
            assert!(slice.commands.starts_with('M'), "{}", slice.commands);
            assert!(slice.commands.contains(" A "), "{}", slice.commands);
            assert!(slice.commands.ends_with('Z'), "{}", slice.commands);
        }
        assert!(
            view.model_slices[0].commands.starts_with("M 20 0 "),
            "{}",
            view.model_slices[0].commands
        );
        assert!(
            view.model_slices[0].commands.contains("A 20 20 0 1 1"),
            "216° arc"
        );
        assert!(
            view.model_slices[1].commands.contains("A 20 20 0 0 1"),
            "144° arc"
        );
    }

    #[test]
    fn a_zero_week_hides_the_share_line() {
        let snapshot = ring_snapshot(&[], &[]);
        assert!(!rings(&snapshot, ShareRings::Money, SharePeriod::Week).shares_visible);
        assert!(!rings(&snapshot, ShareRings::Money, SharePeriod::Today).shares_visible);
    }

    #[test]
    fn off_hides_the_line_and_today_uses_todays_lists() {
        let mut snapshot = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
        snapshot.today_models = share_list(&[("sonnet", 1.0)]);
        snapshot.today_agents = share_list(&[("OpenCode", 1.0)]);
        assert!(!rings(&snapshot, ShareRings::Off, SharePeriod::Week).shares_visible);
        assert!(
            rings(&snapshot, ShareRings::Off, SharePeriod::Week)
                .model_slices
                .is_empty()
        );
        let week = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        assert!(week.shares_visible);
        assert_eq!(week.model_legend[0].label, "opus");
        let today = rings(&snapshot, ShareRings::Money, SharePeriod::Today);
        assert!(today.shares_visible);
        assert_eq!(today.model_legend[0].label, "sonnet");
        assert_eq!(today.agent_legend[0].label, "OpenCode");
    }

    #[test]
    fn month_rings_read_the_month_lists_once_the_month_is_known() {
        let snapshot = month_snapshot(
            &[("haiku", 2.0), ("opus", 1.0)],
            &[("OpenCode", 2.0), ("Claude", 1.0)],
        );
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
        assert!(view.shares_visible);
        assert_eq!(view.model_legend[0].label, "haiku");
        assert_eq!(view.model_legend[1].label, "opus");
        assert_eq!(view.agent_legend[0].label, "OpenCode");
    }

    #[test]
    fn an_unknown_month_hides_the_rings_line_even_with_lists() {
        let mut snapshot = month_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
        snapshot.month_usd = None;
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Month);
        assert!(!view.shares_visible, "an unknown month shows rings");
        assert!(view.model_slices.is_empty());
        assert!(view.agent_slices.is_empty());
        assert!(view.model_legend.is_empty());
    }

    #[test]
    fn token_mode_orders_by_tokens_not_money_and_labels_compact_amounts() {
        let mut snapshot = token_snapshot(
            &[
                ("sonnet", 9_400),
                ("opus", 950),
                ("haiku", 23_000_000),
                ("big", 1_200_000_000),
            ],
            &[("Claude", 1_200_030_350)],
        );
        snapshot.week_models[0].usd = 50.0;
        snapshot.week_models[1].usd = 40.0;
        let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
        let legend: Vec<&str> = view
            .model_legend
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(legend, ["big", "haiku", "sonnet", "opus"]);
        let amounts: Vec<&str> = view
            .model_legend
            .iter()
            .map(|entry| entry.amount.as_str())
            .collect();
        assert_eq!(amounts, ["1.2B", "23M", "9.4k", "950"]);
        assert_eq!(view.model_legend[1].percent, "2%");
        assert_eq!(view.model_legend[0].percent, "98%");
        assert!(view.model_slices.len() >= 3, "the token slices vanished");
    }

    #[test]
    fn token_mode_breaks_ties_by_label_and_merges_the_merged_amount_into_other() {
        let snapshot = token_snapshot(
            &[
                ("alpha", 5_000),
                ("beta", 5_000),
                ("gamma", 4_000),
                ("delta", 3_000),
                ("eps", 2_000),
            ],
            &[("Claude", 19_000)],
        );
        let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
        let legend: Vec<&str> = view
            .model_legend
            .iter()
            .map(|entry| entry.label.as_str())
            .collect();
        assert_eq!(legend, ["alpha", "beta", "gamma", "Other"]);
        assert_eq!(view.model_legend[3].amount, "5.0k");
        assert_eq!(view.model_legend[0].percent, "26%");
        assert_eq!(view.model_legend[3].percent, "26%");
        assert_eq!(view.model_slices.len(), 4);
    }

    #[test]
    fn a_lone_small_token_share_prints_the_plain_number() {
        let snapshot = token_snapshot(&[("opus", 950)], &[("Claude", 950)]);
        let view = rings(&snapshot, ShareRings::Tokens, SharePeriod::Week);
        assert_eq!(view.model_legend[0].amount, "950");
        assert_eq!(view.model_legend[0].percent, "100%");
    }

    #[test]
    fn each_measure_hides_the_line_when_its_period_counted_nothing() {
        let money_only = ring_snapshot(&[("opus", 5.0)], &[("Claude", 5.0)]);
        assert!(rings(&money_only, ShareRings::Money, SharePeriod::Week).shares_visible);
        assert!(
            !rings(&money_only, ShareRings::Tokens, SharePeriod::Week).shares_visible,
            "token rings drew a week that counted no tokens"
        );
        let tokens_only = token_snapshot(&[("opus", 5_000)], &[("Claude", 5_000)]);
        assert!(rings(&tokens_only, ShareRings::Tokens, SharePeriod::Week).shares_visible);
        assert!(
            !rings(&tokens_only, ShareRings::Money, SharePeriod::Week).shares_visible,
            "money rings drew a week that cost no money"
        );
    }

    #[test]
    fn the_money_amount_is_whole_dollars_from_ten_cents_below_and_a_floor_under_a_cent() {
        let snapshot = ring_snapshot(
            &[("big", 955.4), ("cents", 9.4), ("mote", 0.001)],
            &[("Claude", 964.801)],
        );
        let view = rings(&snapshot, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_legend[0].amount, "$955");
        assert_eq!(view.model_legend[1].amount, "$9.40");
        assert_eq!(view.model_legend[2].amount, "<$0.01");
    }

    fn shares_window(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandWindow {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let snapshot = month_snapshot(models, agents);
        let view = expanded_view(
            &snapshot,
            utc("2026-11-25T06:20:00Z"),
            ShareRings::Money,
            SharePeriod::Month,
            true,
        );
        show_expanded(&island, &view);
        crate::test_platform::render_last_window(640, 200);
        island
    }

    #[test]
    fn the_two_share_pairs_split_the_panel_width_evenly() {
        let island = shares_window(
            &[
                ("opus", 1014.4),
                ("qwen3.8-flash-next", 9.51),
                ("sonnet", 3.96),
                ("haiku", 3.0),
            ],
            &[("Claude", 1021.0), ("OpenCode", 9.51)],
        );
        let models = island.get_model_pair_width();
        let agents = island.get_agent_pair_width();
        assert!(models > 0.0, "the model pair was given no width");
        assert!(agents > 0.0, "the agent pair was given no width");
        assert!(
            (models - agents).abs() < 0.01,
            "the model pair took {models}px and the agent pair {agents}px: the halves must be equal"
        );
    }

    #[test]
    fn the_real_share_row_splits_the_panel_the_way_the_probe_measures_it() {
        let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let footer_rows_height = 16.0;
        let above_footer = (island.get_island_y() + island.get_expanded_height()
            - 4.0 * footer_rows_height) as usize;
        let mut xs: Vec<usize> = Vec::new();
        for (index, pixel) in buffer.iter().enumerate() {
            if index / 640 >= above_footer {
                continue;
            }
            let brightest = pixel
                .r
                .max(pixel.g)
                .max(pixel.b)
                .saturating_sub(pixel.r.min(pixel.g).min(pixel.b));
            if brightest > 40 {
                xs.push(index % 640);
            }
        }
        xs.sort_unstable();
        let mut clusters: Vec<Vec<usize>> = Vec::new();
        for x in xs {
            match clusters.last_mut() {
                Some(last) if x - *last.last().unwrap() <= 40 => last.push(x),
                _ => clusters.push(vec![x]),
            }
        }
        let means: Vec<f64> = clusters
            .iter()
            .map(|cluster| cluster.iter().sum::<usize>() as f64 / cluster.len() as f64)
            .collect();
        assert_eq!(
            clusters.len(),
            2,
            "the two coloured share rings did not form two clusters: {means:?} from {clusters:?}",
        );
        let expected_half = (380.0 - 2.0 * 14.0 - 12.0) / 2.0;
        let expected_distance = expected_half + 12.0;
        let distance = means[1] - means[0];
        assert!(
            (distance - expected_distance).abs() < 3.0,
            "the rings the user sees are {distance}px apart, half the panel content plus \
             the spacing is {expected_distance}px: the row in the panel and the measured \
             probe row are not the same row"
        );
    }

    #[test]
    fn the_details_link_sits_above_the_footer_numbers() {
        let _island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let rows_where = |test: &dyn Fn(&slint::Rgb8Pixel) -> bool| -> Vec<usize> {
            (0..200)
                .filter(|y| (0..640).any(|x| test(&buffer[y * 640 + x])))
                .collect()
        };
        let blue = rows_where(&|pixel| {
            pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        });
        let white = rows_where(&|pixel| pixel.r > 220 && pixel.g > 220 && pixel.b > 220);
        let details_bottom = *blue.last().expect("the Details link is drawn");
        let lowest_text = *white.last().expect("the footer numbers are drawn");
        assert!(
            lowest_text > details_bottom,
            "the footer numbers (lowest white row {lowest_text}) must be below 'Details ›' (down to row {details_bottom})"
        );
    }

    #[test]
    fn a_pointer_click_on_the_details_link_opens_details() {
        let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let blue: Vec<(usize, usize)> = buffer
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                (300..520).contains(&(index % 640))
                    && pixel.b > 150
                    && pixel.b.saturating_sub(pixel.r) > 90
                    && pixel.b.saturating_sub(pixel.g) > 50
            })
            .map(|(index, _)| (index % 640, index / 640))
            .collect();
        assert!(blue.len() >= 40, "no blue 'Details ›' link is drawn");
        let centre_x = blue.iter().map(|(x, _)| *x).sum::<usize>() as f32 / blue.len() as f32;
        let centre_y = blue.iter().map(|(_, y)| *y).sum::<usize>() as f32 / blue.len() as f32;
        let opened = Rc::new(Cell::new(0));
        let counter = Rc::clone(&opened);
        island.on_open_details(move || {
            counter.set(counter.get() + 1);
        });
        let position = slint::LogicalPosition::new(centre_x, centre_y);
        let button = slint::platform::PointerEventButton::Left;
        let window = island.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        window.dispatch_event(WindowEvent::PointerExited);
        assert_eq!(
            opened.get(),
            1,
            "a click on the 'Details ›' link at ({centre_x}, {centre_y}) did not reach it"
        );
    }

    #[test]
    fn the_refresh_link_is_drawn_left_of_the_details_link() {
        let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let blue = |x: usize, y: usize| {
            let pixel = &buffer[y * 640 + x];
            pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        };
        let count = (40..200)
            .flat_map(|y| (100..300).map(move |x| (x, y)))
            .filter(|(x, y)| blue(*x, *y))
            .count();
        assert!(
            count >= 40,
            "the row shows no blue '↻ Refresh' link on the left ({count} blue pixels)"
        );
        assert!(
            island.get_refresh_link_x() < island.get_island_x() + 190.0,
            "the Refresh link sits in the right half at {}",
            island.get_refresh_link_x()
        );
        assert_eq!(
            island.get_refresh_cursor(),
            MouseCursorInner::BuiltIn(BuiltInMouseCursor::Pointer)
        );
    }

    #[test]
    fn a_pointer_click_on_the_refresh_link_refreshes() {
        let island = shares_window(&[("opus", 1014.4)], &[("Claude", 1021.0)]);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let blue: Vec<(usize, usize)> = buffer
            .iter()
            .enumerate()
            .filter(|(index, pixel)| {
                (100..300).contains(&(index % 640))
                    && pixel.b > 150
                    && pixel.b.saturating_sub(pixel.r) > 90
                    && pixel.b.saturating_sub(pixel.g) > 50
            })
            .map(|(index, _)| (index % 640, index / 640))
            .collect();
        assert!(blue.len() >= 40, "no blue '↻ Refresh' link is drawn");
        let centre_x = blue.iter().map(|(x, _)| *x).sum::<usize>() as f32 / blue.len() as f32;
        let centre_y = blue.iter().map(|(_, y)| *y).sum::<usize>() as f32 / blue.len() as f32;
        let refreshed = Rc::new(Cell::new(0));
        let counter = Rc::clone(&refreshed);
        island.on_refresh(move || {
            counter.set(counter.get() + 1);
        });
        let position = slint::LogicalPosition::new(centre_x, centre_y);
        let button = slint::platform::PointerEventButton::Left;
        let window = island.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        window.dispatch_event(WindowEvent::PointerExited);
        assert_eq!(
            refreshed.get(),
            1,
            "a click on the '↻ Refresh' link at ({centre_x}, {centre_y}) did not reach it"
        );
    }

    #[test]
    fn both_legends_show_every_name_in_full_at_the_real_panel_width() {
        let island = shares_window(
            &[("opus", 1014.4), ("sonnet", 3.96), ("haiku", 3.0)],
            &[("Claude", 1021.0), ("OpenCode", 9.51)],
        );
        assert!(
            island.get_model_names_width() >= island.get_model_names_preferred() - 0.01,
            "a model name is elided: the column is {}px, the widest name needs {}px",
            island.get_model_names_width(),
            island.get_model_names_preferred(),
        );
        assert!(
            island.get_agent_names_width() >= island.get_agent_names_preferred() - 0.01,
            "an agent name is elided: the column is {}px, the widest name needs {}px",
            island.get_agent_names_width(),
            island.get_agent_names_preferred(),
        );
    }

    #[test]
    fn a_wider_amount_elides_the_agent_name_rather_than_overflowing_the_pair() {
        let island = shares_window(
            &[("opus", 12345.4)],
            &[("Claude", 12345.4), ("OpenCode", 1234.0)],
        );
        assert!(
            island.get_agent_names_width() < island.get_agent_names_preferred(),
            "the name column was given its full {}px even though the amounts are too wide: \
             an elided name would be cut and untested",
            island.get_agent_names_preferred(),
        );
    }

    #[test]
    fn the_amount_columns_take_no_more_room_than_their_widest_amount() {
        let island = shares_window(
            &[("opus", 1014.4), ("sonnet", 3.96), ("haiku", 3.0)],
            &[("Claude", 1021.0), ("OpenCode", 9.51)],
        );
        assert!(
            island.get_model_amounts_width() > 0.0,
            "the model amount column was given no width"
        );
        assert!(
            island.get_model_amounts_width() <= island.get_model_amounts_preferred() + 0.01,
            "the model amount column took {}px, its widest amount needs only {}px",
            island.get_model_amounts_width(),
            island.get_model_amounts_preferred(),
        );
        assert!(
            island.get_agent_amounts_width() <= island.get_agent_amounts_preferred() + 0.01,
            "the agent amount column took {}px, its widest amount needs only {}px",
            island.get_agent_amounts_width(),
            island.get_agent_amounts_preferred(),
        );
    }

    #[test]
    fn compact_token_amounts_never_show_a_value_that_belongs_in_the_next_unit() {
        let shown: Vec<String> = [
            999_u64,
            1_000,
            9_949,
            9_950,
            9_999,
            10_000,
            999_499,
            999_500,
            999_999,
            1_000_000,
            9_999_999,
            999_999_999,
            1_000_000_000,
        ]
        .into_iter()
        .map(token_amount)
        .collect();
        assert_eq!(
            shown,
            [
                "999", "1.0k", "9.9k", "10k", "10k", "10k", "999k", "1.0M", "1.0M", "1.0M", "10M",
                "1.0B", "1.0B"
            ]
            .map(String::from)
        );
    }

    #[test]
    fn compact_money_amounts_never_show_a_value_that_belongs_in_the_next_unit() {
        let shown: Vec<String> = [
            0.001_f64, 0.0049, 0.005, 0.01, 9.99, 9.994, 9.995, 9.999, 10.0, 12345.4, 99999.5,
        ]
        .into_iter()
        .map(money_amount)
        .collect();
        assert_eq!(
            shown,
            [
                "<$0.01", "<$0.01", "$0.01", "$0.01", "$9.99", "$9.99", "$9.99", "$10", "$10",
                "$12345", "$100000"
            ]
            .map(String::from)
        );
        assert_eq!(money_amount(0.0), "$0.00");
    }

    #[test]
    fn a_model_that_cost_nothing_is_invisible_in_money_mode_and_visible_in_token_mode() {
        let paid = [("opus", 6.0), ("sonnet", 3.0), ("qwen3.8-flash-next", 0.4)];
        let mixed = {
            let mut snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
            snapshot.week_models = vec![
                Share {
                    label: "opus".to_string(),
                    usd: 6.0,
                    tokens: 60_000,
                },
                Share {
                    label: "sonnet".to_string(),
                    usd: 3.0,
                    tokens: 30_000,
                },
                Share {
                    label: "qwen3.8-flash-next".to_string(),
                    usd: 0.4,
                    tokens: 4_000,
                },
                Share {
                    label: "free".to_string(),
                    usd: 0.0,
                    tokens: 90_000,
                },
            ];
            snapshot.week_agents = vec![
                Share {
                    label: "Claude".to_string(),
                    usd: 9.4,
                    tokens: 93_000,
                },
                Share {
                    label: "OpenCode".to_string(),
                    usd: 0.0,
                    tokens: 91_000,
                },
            ];
            snapshot
        };
        let without_free = {
            let mut snapshot = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
            snapshot.week_models = paid
                .into_iter()
                .map(|(label, usd)| Share {
                    label: label.to_string(),
                    usd,
                    tokens: 0,
                })
                .collect();
            snapshot.week_agents = vec![Share {
                label: "Claude".to_string(),
                usd: 9.4,
                tokens: 0,
            }];
            snapshot
        };
        assert_eq!(
            rings(&mixed, ShareRings::Money, SharePeriod::Week),
            rings(&without_free, ShareRings::Money, SharePeriod::Week),
            "a model that cost nothing changes what the money mode shows"
        );
        let token_view = rings(&mixed, ShareRings::Tokens, SharePeriod::Week);
        assert_eq!(token_view.model_legend.len(), 4);
        assert_eq!(token_view.model_legend[0].label, "free");
    }

    #[test]
    fn the_off_island_is_narrower_than_the_fuller_island_by_the_ring_box_and_its_padding() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let snapshot = snapshot(
            Collapsed::Idle { today_usd: 0.0 },
            LimitRings {
                five_hour: Some(ring(60.0)),
                week: None,
                fuller: Some(ring(60.0)),
            },
        );
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Fuller,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(640, 200);
        let with_ring = island.get_island_width();
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                LimitRingMode::Off,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(640, 200);
        let without_ring = island.get_island_width();
        assert_eq!(
            with_ring - without_ring,
            18.0 + 8.0,
            "the Off island must lose exactly the ring box and its left padding"
        );
    }

    #[test]
    fn the_remaining_share_arc_is_drawn_with_round_caps() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_loading(false);
        island.set_running(false);
        island.set_ring_visible(true);
        island.set_ring_known(true);
        island.set_ring_left(25.0);
        island.set_ring_tone(2);
        island.set_ring_has_inner(false);
        island.set_ring_inner_known(false);
        island.set_ring_refreshing(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let centre_x = island.get_island_x() + island.get_island_width() - 10.0 - 9.0;
        let centre_y = island.get_island_y() + island.get_island_height() / 2.0;
        let pixel = |x: f32, y: f32| -> slint::Rgb8Pixel {
            buffer[y.floor() as usize * 640 + x.floor() as usize]
        };
        let past_the_arc_end = pixel(centre_x + 0.5, centre_y - 7.5);
        assert!(
            u16::from(past_the_arc_end.r) > u16::from(past_the_arc_end.g) + 32,
            "no round cap sticks past the arc end at ({}, {}): {past_the_arc_end:?}",
            centre_x + 0.5,
            centre_y - 7.5,
        );
        let at_the_centre = pixel(centre_x, centre_y);
        assert!(
            !(at_the_centre.r > 0x80 && at_the_centre.g < 0x80 && at_the_centre.b < 0x80),
            "the middle of the ring is painted red, so this is not a ring: {at_the_centre:?}"
        );
    }

    #[test]
    fn three_wide_totals_still_fit_the_footer() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let snapshot = month_snapshot(&[("opus", 12345.67)], &[("Claude", 12345.67)]);
        let mut view = expanded_view(
            &snapshot,
            utc("2026-11-25T06:20:00Z"),
            ShareRings::Money,
            SharePeriod::Month,
            true,
        );
        assert_eq!(view.month, "$12345.67");
        let odometers = IslandOdometers::default();
        odometers.show_expanded(&island, &view);
        let widest = "$12,345.67".to_string();
        view.today = widest.clone();
        view.week = widest.clone();
        view.month = widest.clone();
        odometers.show_expanded(&island, &view);
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        let three = island.get_footer_width();
        view.month = String::new();
        odometers.show_expanded(&island, &view);
        crate::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        let without_month = island.get_footer_width();
        assert!(
            three > without_month,
            "the 30 days column takes no room: {three}px with it, {without_month}px without it"
        );
        let room = island.get_footer_room();
        assert!(
            three <= room,
            "three \"$12,345.67\" columns need {three}px, the footer has {room}px"
        );
    }

    #[derive(Debug)]
    enum Op {
        Move(f64, f64),
        Line(f64, f64),
        Arc {
            radius: f64,
            large: bool,
            sweep: bool,
            to: (f64, f64),
        },
        Close,
    }

    fn parse_ops(commands: &str) -> Vec<Op> {
        let tokens: Vec<&str> = commands.split_whitespace().collect();
        let number = |index: usize| -> f64 {
            tokens[index]
                .parse()
                .unwrap_or_else(|_| panic!("bad number {:?} in {commands}", tokens[index]))
        };
        let mut ops = Vec::new();
        let mut index = 0;
        while index < tokens.len() {
            match tokens[index] {
                "M" => {
                    ops.push(Op::Move(number(index + 1), number(index + 2)));
                    index += 3;
                }
                "L" => {
                    ops.push(Op::Line(number(index + 1), number(index + 2)));
                    index += 3;
                }
                "A" => {
                    assert_eq!(number(index + 1), number(index + 2), "{commands}");
                    assert_eq!(number(index + 3), 0.0, "{commands}");
                    ops.push(Op::Arc {
                        radius: number(index + 1),
                        large: tokens[index + 4] == "1",
                        sweep: tokens[index + 5] == "1",
                        to: (number(index + 6), number(index + 7)),
                    });
                    index += 8;
                }
                "Z" => {
                    ops.push(Op::Close);
                    index += 1;
                }
                other => panic!("unknown command {other} in {commands}"),
            }
        }
        ops
    }

    type Point = (f64, f64);

    fn arc_points(
        from: Point,
        to: Point,
        radius: f64,
        large: bool,
        sweep: bool,
    ) -> Option<(Point, Vec<Point>)> {
        if from == to {
            return None;
        }
        let (x1p, y1p) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
        let mut r = radius;
        let lambda = (x1p * x1p + y1p * y1p) / (r * r);
        if lambda > 1.0 {
            r *= lambda.sqrt();
        }
        let numerator = (r * r * r * r - r * r * y1p * y1p - r * r * x1p * x1p).max(0.0);
        let denominator = r * r * y1p * y1p + r * r * x1p * x1p;
        let sign = if large != sweep { 1.0 } else { -1.0 };
        let coef = sign * (numerator / denominator).sqrt();
        let centre = (
            coef * y1p + (from.0 + to.0) / 2.0,
            -coef * x1p + (from.1 + to.1) / 2.0,
        );
        let start = (from.1 - centre.1).atan2(from.0 - centre.0);
        let end = (to.1 - centre.1).atan2(to.0 - centre.0);
        let mut delta = end - start;
        if sweep && delta < 0.0 {
            delta += 2.0 * PI;
        }
        if !sweep && delta > 0.0 {
            delta -= 2.0 * PI;
        }
        let steps = 180;
        let points = (1..=steps)
            .map(|step| {
                let angle = start + delta * step as f64 / steps as f64;
                (centre.0 + r * angle.cos(), centre.1 + r * angle.sin())
            })
            .collect();
        Some((centre, points))
    }

    struct Traced {
        polygons: Vec<Vec<(f64, f64)>>,
        centres: Vec<(f64, f64)>,
        omitted_arcs: usize,
    }

    fn trace(commands: &str) -> Traced {
        let mut polygons: Vec<Vec<(f64, f64)>> = Vec::new();
        let mut centres = Vec::new();
        let mut omitted_arcs = 0;
        let mut current: Vec<(f64, f64)> = Vec::new();
        for op in parse_ops(commands) {
            match op {
                Op::Move(x, y) => {
                    if current.len() > 1 {
                        polygons.push(std::mem::take(&mut current));
                    }
                    current = vec![(x, y)];
                }
                Op::Line(x, y) => current.push((x, y)),
                Op::Arc {
                    radius,
                    large,
                    sweep,
                    to,
                } => {
                    let from = *current.last().expect("arc after a point");
                    match arc_points(from, to, radius, large, sweep) {
                        Some((centre, points)) => {
                            centres.push(centre);
                            current.extend(points);
                        }
                        None => {
                            omitted_arcs += 1;
                            current.push(to);
                        }
                    }
                }
                Op::Close => polygons.push(std::mem::take(&mut current)),
            }
        }
        if current.len() > 1 {
            polygons.push(current);
        }
        Traced {
            polygons,
            centres,
            omitted_arcs,
        }
    }

    fn winding(polygons: &[Vec<(f64, f64)>], point: (f64, f64)) -> i32 {
        let mut total = 0;
        for polygon in polygons {
            for index in 0..polygon.len() {
                let a = polygon[index];
                let b = polygon[(index + 1) % polygon.len()];
                let cross = (b.0 - a.0) * (point.1 - a.1) - (point.0 - a.0) * (b.1 - a.1);
                if a.1 <= point.1 {
                    if b.1 > point.1 && cross > 0.0 {
                        total += 1;
                    }
                } else if b.1 <= point.1 && cross < 0.0 {
                    total -= 1;
                }
            }
        }
        total
    }

    fn filled_area(commands: &str) -> f64 {
        let traced = trace(commands);
        let step = 0.25;
        let mut count = 0usize;
        for ix in 0..160 {
            for iy in 0..160 {
                let point = ((ix as f64 + 0.5) * step, (iy as f64 + 0.5) * step);
                if winding(&traced.polygons, point) != 0 {
                    count += 1;
                }
            }
        }
        count as f64 * step * step
    }

    fn polygon_area(commands: &str) -> f64 {
        trace(commands)
            .polygons
            .iter()
            .map(|polygon| {
                let mut twice = 0.0;
                for index in 0..polygon.len() {
                    let a = polygon[index];
                    let b = polygon[(index + 1) % polygon.len()];
                    twice += a.0 * b.1 - b.0 * a.1;
                }
                (twice / 2.0).abs()
            })
            .sum()
    }

    const ANNULUS: f64 = PI * (20.0 * 20.0 - 13.0 * 13.0);

    fn radius_of(point: (f64, f64)) -> f64 {
        ((point.0 - 20.0).powi(2) + (point.1 - 20.0).powi(2)).sqrt()
    }

    fn model_slices_of(shares: &[(&str, f64)]) -> Vec<SliceView> {
        let snapshot = ring_snapshot(shares, &[("Claude", 1.0)]);
        rings(&snapshot, ShareRings::Money, SharePeriod::Week).model_slices
    }

    fn check_sector(commands: &str, expected_sweep: f64) {
        let ops = parse_ops(commands);
        let points: Vec<(f64, f64)> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Move(x, y) | Op::Line(x, y) => Some((*x, *y)),
                Op::Arc { to, .. } => Some(*to),
                Op::Close => None,
            })
            .collect();
        assert_eq!(points.len(), 4, "{commands}");
        for (point, radius) in points.iter().zip([20.0, 20.0, 13.0, 13.0]) {
            assert!(
                (radius_of(*point) - radius).abs() < 0.003,
                "{point:?} not on radius {radius}: {commands}"
            );
        }
        let flags: Vec<(bool, bool)> = ops
            .iter()
            .filter_map(|op| match op {
                Op::Arc { large, sweep, .. } => Some((*large, *sweep)),
                _ => None,
            })
            .collect();
        assert_eq!(
            flags,
            vec![
                (expected_sweep > 180.0, true),
                (expected_sweep > 180.0, false)
            ],
            "{commands}"
        );
        let traced = trace(commands);
        for centre in traced.centres.iter().filter(|_| expected_sweep >= 5.0) {
            assert!(
                (centre.0 - 20.0).abs() < 0.05 && (centre.1 - 20.0).abs() < 0.05,
                "arc centre {centre:?} is not the ring centre: {commands}"
            );
        }
    }

    #[test]
    fn random_slices_lie_on_the_two_radii_with_right_flags_and_area() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
        for _ in 0..25 {
            let count = 2 + (next() % 7) as usize;
            let mut shares: Vec<(&str, f64)> = (0..count)
                .map(|index| (names[index], 0.5 + (next() % 10_000) as f64 / 100.0))
                .collect();
            shares.sort_by(|a, b| b.1.total_cmp(&a.1));
            let slices = model_slices_of(&shares);
            let shown: Vec<f64> = if shares.len() <= 4 {
                shares.iter().map(|share| share.1).collect()
            } else {
                let mut shown: Vec<f64> = shares.iter().take(3).map(|share| share.1).collect();
                shown.push(shares.iter().skip(3).map(|share| share.1).sum());
                shown
            };
            let total: f64 = shown.iter().sum();
            assert_eq!(slices.len(), shown.len());
            let mut area = 0.0;
            let mut start_angle: f64 = 0.0;
            for (slice, usd) in slices.iter().zip(&shown) {
                let sweep = usd / total * 360.0;
                check_sector(&slice.commands, sweep);
                let Some(Op::Move(x, y)) = parse_ops(&slice.commands).into_iter().next() else {
                    panic!("no move: {}", slice.commands);
                };
                let expected_start = (
                    20.0 + 20.0 * start_angle.to_radians().sin(),
                    20.0 - 20.0 * start_angle.to_radians().cos(),
                );
                assert!(
                    (x - expected_start.0).abs() < 0.003 && (y - expected_start.1).abs() < 0.003,
                    "slice should start at {start_angle:.2}° {expected_start:?}: {}",
                    slice.commands
                );
                start_angle += sweep;
                let expected = ANNULUS * sweep / 360.0;
                let got = polygon_area(&slice.commands);
                assert!(
                    (got - expected).abs() < 0.02 * expected + 0.5,
                    "sector {sweep:.3}° area {got:.2} != {expected:.2}: {}",
                    slice.commands
                );
                area += got;
            }
            assert!(
                (area - ANNULUS).abs() < 2.0,
                "ring area {area} != {ANNULUS}"
            );
        }
    }

    #[test]
    fn a_full_ring_leaves_the_centre_hollow_under_the_nonzero_rule() {
        let slices = model_slices_of(&[("opus", 5.0)]);
        assert_eq!(slices.len(), 1);
        let traced = trace(&slices[0].commands);
        assert_eq!(traced.omitted_arcs, 0);
        assert_eq!(winding(&traced.polygons, (20.0, 20.0)), 0, "centre filled");
        assert_ne!(winding(&traced.polygons, (20.0, 3.5)), 0, "ring top empty");
        assert_ne!(
            winding(&traced.polygons, (36.5, 20.0)),
            0,
            "ring right empty"
        );
        assert_eq!(winding(&traced.polygons, (0.5, 0.5)), 0, "corner filled");
        let area = filled_area(&slices[0].commands);
        assert!(
            (area - ANNULUS).abs() < 2.0,
            "full ring area {area} vs {ANNULUS}"
        );
    }

    #[test]
    fn thin_slices_under_one_degree_still_draw() {
        for (big, small) in [(100.0, 0.5), (1000.0, 1.0), (1000.0, 0.1)] {
            let slices = model_slices_of(&[("big", big), ("small", small)]);
            let sweep = small / (big + small) * 360.0;
            check_sector(&slices[1].commands, sweep);
            let got = polygon_area(&slices[1].commands);
            let expected = ANNULUS * sweep / 360.0;
            assert!(
                (got - expected).abs() < 0.1 * expected + 0.01,
                "{sweep:.3}° slice area {got} != {expected}: {}",
                slices[1].commands
            );
            let big_area = polygon_area(&slices[0].commands);
            assert!(
                (big_area - (ANNULUS - expected)).abs() < 2.0,
                "big slice area {big_area}: {}",
                slices[0].commands
            );
        }
    }

    #[test]
    fn a_dominant_model_next_to_a_fraction_of_a_cent_still_fills_the_ring() {
        let view = ring_snapshot(&[("opus", 845.20), ("haiku", 0.002)], &[("Claude", 1.0)]);
        let view = rings(&view, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_legend.len(), 2);
        assert_eq!(view.model_legend[1].percent, "<1%");
        assert_eq!(view.model_slices.len(), 1);
        let big = &view.model_slices[0].commands;
        let traced = trace(big);
        let area = filled_area(big);
        assert_eq!(
            traced.omitted_arcs, 0,
            "the 99.9998% slice has arcs with equal end points: {big}"
        );
        assert!(
            (area - ANNULUS).abs() < 2.0,
            "the ring is empty: area {area} of {ANNULUS}"
        );
    }

    #[test]
    fn a_share_too_small_to_draw_is_left_out_of_the_slices_but_stays_in_the_legend() {
        let view = ring_snapshot(
            &[("opus", 845.20), ("sonnet", 0.30), ("haiku", 0.002)],
            &[("Claude", 1.0)],
        );
        let view = rings(&view, ShareRings::Money, SharePeriod::Week);
        assert_eq!(view.model_legend.len(), 3);
        assert_eq!(view.model_legend[2].percent, "<1%");
        assert_eq!(view.model_slices.len(), 2);
        let total = 845.20 + 0.30 + 0.002;
        let big_sweep = 845.20 / total * 360.0;
        let mid_sweep = 0.30 / total * 360.0;
        check_sector(&view.model_slices[0].commands, big_sweep);
        check_sector(&view.model_slices[1].commands, mid_sweep);
        for slice in &view.model_slices {
            assert_eq!(trace(&slice.commands).omitted_arcs, 0, "{}", slice.commands);
        }
        let big_area = polygon_area(&view.model_slices[0].commands);
        let big_expected = ANNULUS * big_sweep / 360.0;
        assert!(
            (big_area - big_expected).abs() < 0.02 * big_expected + 0.5,
            "dominant slice area {big_area} != {big_expected}"
        );
    }
    #[test]
    fn unknown_limits_keep_the_ring_slot_in_every_mode_but_off() {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        let unknown = snapshot(Collapsed::Idle { today_usd: 0.0 }, LimitRings::default());
        show_collapsed(
            &island,
            &collapsed_view(
                &unknown,
                LimitRingMode::Off,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        crate::test_platform::render_last_window(640, 200);
        let off = island.get_island_width();
        for mode in [
            LimitRingMode::Both,
            LimitRingMode::FiveHour,
            LimitRingMode::Week,
            LimitRingMode::Fuller,
        ] {
            let view = collapsed_view(
                &unknown,
                mode,
                OuterRing::FiveHour,
                true,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            );
            assert!(
                view.ring_visible,
                "{mode:?} hides the ring while limits are unknown"
            );
            show_collapsed(&island, &view);
            crate::test_platform::render_last_window(640, 200);
            assert!(
                island.get_island_width() > off,
                "{mode:?} island is as narrow as Off while limits are unknown"
            );
            assert!(!island.get_ring_known());
        }
    }
}
