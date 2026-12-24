mod bar_mark;
mod compact_text;
mod empty_text;
mod fold_clicks;
mod folds;
mod font;
mod footer_totals;
mod hidden_limits;
mod limit_bars;
mod limit_tiles;
mod machine_icons;
mod machine_limits;
mod machines;
mod mark_edge;
mod odometer;
mod ring_geometry;
mod ring_render;
mod row_flip;
mod row_view;
mod share_flip;
mod share_groups;
mod share_panel;
mod share_roll;
mod share_totals;
mod shares;
mod shares_row;
mod shown_models;
mod slice_geometry;
mod speed_fade;
mod speed_island;
mod speed_switches;
mod switches;
mod time_mark;
mod turn_tick;

use super::*;
use crate::OdometerGlyph;
use crate::presence_driver::presence_target;
use chrono::{DateTime, Utc};
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, LimitBar, LimitRing, LimitRings, SessionRow, Share};
use magic_island_protocol::SpeedWindowSwitches;
use magic_island_settings::{
    IslandSpeedMode, LimitRingMode, OuterRing, Settings, SharePeriod, ShareRings, TimeMark,
};
use magic_island_ui_kit::limit_text::*;
use slint::platform::WindowEvent;
use std::collections::BTreeSet;
use std::time::Duration;

fn show_collapsed(island: &IslandWindow, view: &CollapsedView) {
    IslandOdometers::default().show_collapsed(island, view);
}

fn show_expanded(island: &IslandWindow, view: &ExpandedView) {
    IslandOdometers::default().show_expanded(island, view);
}

fn snapshot(collapsed: Collapsed, rings: LimitRings) -> IslandSnapshot {
    IslandSnapshot {
        collapsed,
        period: Period::default(),
        live_tokens_per_second: None,
        combined: None,
        rows: Vec::new(),
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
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

fn switches(
    rings: ShareRings,
    period: SharePeriod,
    mode: LimitRingMode,
    outer: OuterRing,
    show_speed: bool,
) -> DisplaySwitches {
    let settings = Settings {
        share_rings: rings,
        share_period: period,
        limit_ring: mode,
        outer_ring: outer,
        ..Settings::default()
    };
    let speed = SpeedWindowSwitches::from_settings(&settings);
    speed.set_shown(show_speed);
    DisplaySwitches::new(speed)
}

impl IslandOdometers {
    fn row_cost_identity(&self, index: usize) -> Option<ModelRc<OdometerGlyph>> {
        self.held.borrow().get(index).map(|row| row.cost.glyphs())
    }

    fn flip_running(&self) -> bool {
        self.flip.borrow().running
    }

    fn stop_flip(&self) {
        self.flip.borrow().timer.stop();
    }
}

const ISLAND_W: u32 = 640;
const ISLAND_H: u32 = 200;

const MID_ROLL: Duration = Duration::from_millis(140);
const SETTLE: Duration = Duration::from_millis(560);

fn settle_island() {
    magic_island_ui_kit::test_platform::advance_time(SETTLE);
    magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
}

fn running_view_showing(speed: &str) -> CollapsedView {
    CollapsedView {
        running: true,
        amount: "$46.18".to_string(),
        speed: speed.to_string(),
        count: 2,
        providers: vec![Provider::Claude.key().to_string()],
        ring_visible: true,
        has_inner: false,
        outer_ring: Some(ring_view(37.5)),
        inner_ring: None,
        ..Default::default()
    }
}

fn show_settled(island: &IslandWindow, view: &CollapsedView) {
    show_collapsed(island, view);
    island.set_running_presence(presence_target(view.running));
    island.set_speed_presence(presence_target(!view.speed.is_empty()));
}

fn mark_render_view(mode: LimitRingMode) -> CollapsedView {
    let mut five = ring(60.0);
    five.time_left_percent = 25.0;
    let mut week = week_ring(20.0);
    week.time_left_percent = 90.0;
    collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(46.18) },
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
    let pixels = magic_island_ui_kit::test_platform::render_last_window_to_buffer(width, height);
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

fn ring_sample(island: &IslandWindow, view: &CollapsedView, scale: f32, tone: i32) -> RingSample {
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

fn idle_view(mode: LimitRingMode, rings: LimitRings) -> CollapsedView {
    collapsed_view(
        &snapshot(Collapsed::Idle { usd: Some(1.0) }, rings),
        mode,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    )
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
        model: model.to_string(),
        cost_usd,
        running_since,
        last_activity,
        ..SessionRow::new(Provider::Claude, name)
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
        resets_at: Some(utc(resets_at)),
    }
}

fn expanded(rows: Vec<SessionRow>, bars: Vec<LimitBar>) -> ExpandedView {
    let snapshot = IslandSnapshot {
        rows,
        limit_groups: limit_bars::claude_groups(bars),
        ..snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default())
    };
    expanded_view(
        &snapshot,
        utc("2026-11-25T06:20:00Z"),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    )
}

fn snapshot_with_rows(rows: Vec<SessionRow>) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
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

const CLAUDE_SHADES: [(u8, u8, u8); 4] = [
    (0xe0, 0x7a, 0x4f),
    (0xfe, 0xab, 0x8a),
    (0xae, 0x57, 0x31),
    (0xfe, 0xdf, 0xd2),
];

fn model_share(provider: Provider, label: &str, usd: f64, tokens: u64) -> Share {
    Share {
        label: label.to_string(),
        provider,
        usd,
        tokens,
    }
}

fn claude_share(label: &str, usd: f64, tokens: u64) -> Share {
    model_share(Provider::Claude, label, usd, tokens)
}

fn agent_share(provider: Provider, usd: f64, tokens: u64) -> Share {
    model_share(provider, provider.name(), usd, tokens)
}

fn agent_named(name: &str) -> Provider {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.name() == name)
        .unwrap_or_else(|| panic!("no agent is called {name}"))
}

fn share_list(entries: &[(&str, f64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(label, usd)| claude_share(label, *usd, 0))
        .collect()
}

fn token_share_list(entries: &[(&str, u64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(label, tokens)| claude_share(label, 0.0, *tokens))
        .collect()
}

fn agent_list(entries: &[(&str, f64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(name, usd)| agent_share(agent_named(name), *usd, 0))
        .collect()
}

fn token_agent_list(entries: &[(&str, u64)]) -> Vec<Share> {
    entries
        .iter()
        .map(|(name, tokens)| agent_share(agent_named(name), 0.0, *tokens))
        .collect()
}

fn ring_snapshot(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = share_list(models);
    snapshot.week_agents = agent_list(agents);
    snapshot
}

fn token_snapshot(models: &[(&str, u64)], agents: &[(&str, u64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.week_models = token_share_list(models);
    snapshot.week_agents = token_agent_list(agents);
    snapshot
}

fn month_snapshot(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandSnapshot {
    let mut snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    snapshot.month_usd = Some(models.iter().map(|(_, usd)| *usd).sum());
    snapshot.month_models = share_list(models);
    snapshot.month_agents = agent_list(agents);
    snapshot
}

fn rings(snapshot: &IslandSnapshot, rings: ShareRings, period: SharePeriod) -> ExpandedView {
    expanded_view(snapshot, utc("2026-11-25T06:20:00Z"), rings, period, true)
}

fn shares_window(models: &[(&str, f64)], agents: &[(&str, f64)]) -> IslandWindow {
    let island = crate::test_platform::island_in_bundled_font();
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
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    island
}
