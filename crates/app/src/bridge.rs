use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::island::{
    Collapsed, IslandSnapshot, LimitRing, LimitRings, SessionRow, Share,
};
use magic_island_core::limits::LimitKind;
use magic_island_core::money::format_usd;
use magic_island_core::motion::Side;
use magic_island_core::session::Provider;
use magic_island_core::settings::{
    Choice, IslandSpeedMode, LimitRingMode, OuterRing, Settings, SharePeriod, ShareRings,
    SpeedWindow, TimeMark,
};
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
mod tests;
