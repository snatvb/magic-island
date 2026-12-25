use super::{tip::ChartTip, *};
use limit_strip::{limit_groups, strip_groups};

mod breakdown;
mod chart;
mod chart_pixels;
mod formatting;
mod hover_card;
mod island;
mod layout_pixels;
mod limit_strip;
mod machine_limits;
mod machines;
mod notes;
mod pixel_parity;
mod progress;
mod refresh;
mod row_tip;
mod scroll;
mod tabs;
mod totals;
use crate::Theme;
use crate::app_window::Page;
use crate::chart::{ChartView, level_y};
use chrono::{DateTime, Utc};
use magic_island_domain::limits::{LimitKind, PaceVerdict};
use magic_island_domain::session::Provider;
use magic_island_island::usage::{
    CostByType, ModelShare, ProviderShare, ProviderUsage, TimeShare, TokenTotals, TypeSplit,
    UsagePoint,
};
use magic_island_island::{Collapsed, IslandSnapshot, LimitBar, LimitGroup, LimitRings};
use magic_island_settings::{SharePeriod, ShareRings};
use magic_island_ui_island::IslandWindow;
use magic_island_ui_island::bridge;
use slint::platform::WindowEvent;
use slint::private_unstable_api::re_exports::{BuiltInMouseCursor, MouseCursorInner};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::sync::mpsc;

const SIDEBAR: usize = 160;

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn used(provider: Provider, usd: f64, processed_tokens: u64) -> ProviderUsage {
    ProviderUsage {
        provider,
        usd,
        processed_tokens,
        split: TypeSplit::default(),
    }
}

fn report() -> UsageReport {
    UsageReport {
        period: UsagePeriod::Days7,
        points: vec![
            UsagePoint {
                start: utc("2026-11-27T00:00:00Z"),
                start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                providers: Some(vec![used(Provider::Claude, 410.20, 30_000_000)]),
            },
            UsagePoint {
                start: utc("2026-11-28T00:00:00Z"),
                start_local: utc("2026-11-28T00:00:00Z").naive_utc(),
                providers: None,
            },
            UsagePoint {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                providers: Some(vec![
                    used(Provider::Claude, 5200.00, 300_000_000),
                    used(Provider::OpenCode, 0.31, 12_345),
                ]),
            },
        ],
        complete: false,
        ledger: magic_island_ledger::LedgerProgress::default(),
        usd: 5610.51,
        processed_tokens: 330_012_345,
        providers: vec![
            ProviderShare {
                provider: Provider::Claude,
                usd: 5610.20,
                processed_tokens: 330_000_000,
                share_percent: 99.995,
            },
            ProviderShare {
                provider: Provider::OpenCode,
                usd: 0.31,
                processed_tokens: 12_345,
                share_percent: 0.0055,
            },
        ],
        tokens: TokenTotals {
            input: 4_203_000,
            output: 310_900,
            cache_write: 180_000,
            cache_read: 5_000_000,
        },
        cost_by_type: CostByType {
            input: 9.1,
            output: 2.425,
            cache_write: 0.31,
            cache_read: 1.15,
            agent_reported: 1.53,
        },
        cache_savings_usd: 52_971.36,
        models: vec![
            ModelShare {
                label: "opus".to_string(),
                provider: Provider::Claude,
                usd: 5610.20,
                processed_tokens: 330_000_000,
                share_percent: 99.995,
                split: TypeSplit::default(),
            },
            ModelShare {
                label: "qwen".to_string(),
                provider: Provider::OpenCode,
                usd: 0.31,
                processed_tokens: 12_345,
                share_percent: 0.0055,
                split: TypeSplit::default(),
            },
        ],
        breakdown: vec![
            TimeShare {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                usd: 5200.31,
                processed_tokens: 300_012_345,
                split: TypeSplit::default(),
            },
            TimeShare {
                start: utc("2026-11-27T00:00:00Z"),
                start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                usd: 410.20,
                processed_tokens: 30_000_000,
                split: TypeSplit::default(),
            },
        ],
    }
}

fn fresh_window() -> AppWindow {
    magic_island_ui_kit::test_platform::install();
    let window = new_usage_window().expect("usage window on the software platform");
    window.set_page(Page::Usage);
    window
}

fn open_window() -> AppWindow {
    let window = fresh_window();
    window
        .show()
        .expect("the window shows on the software platform");
    window
}

fn shown(report: UsageReport) -> AppWindow {
    let window = fresh_window();
    state(&window).set_requested_period(period_index(report.period));
    render(&window, &report);
    window
}

fn view() -> ChartView {
    chart_view(&fresh_window())
}

fn tokens_for(usd: f64) -> u64 {
    (usd * 50_000.0).round() as u64
}

fn daily(values: &[Option<(f64, f64)>]) -> UsageReport {
    let points = values
        .iter()
        .enumerate()
        .map(|(day, known)| {
            let start = utc("2026-11-20T00:00:00Z") + chrono::Duration::days(day as i64);
            UsagePoint {
                start,
                start_local: start.naive_utc(),
                providers: known.map(|(claude, opencode)| {
                    let mut providers = vec![used(Provider::Claude, claude, tokens_for(claude))];
                    if opencode > 0.0 {
                        providers.push(used(Provider::OpenCode, opencode, tokens_for(opencode)));
                    }
                    providers
                }),
            }
        })
        .collect();
    UsageReport { points, ..report() }
}

fn clock() -> DateTime<Utc> {
    utc("2026-12-04T13:00:00Z")
}

fn bar(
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

fn month_report() -> UsageReport {
    let values: Vec<Option<(f64, f64)>> = (0..30)
        .map(|day| {
            let wave = 90.0 * (day as f64 * 0.7).sin().abs();
            let spike = if day == 12 { 260.0 } else { 0.0 };
            let opencode = if day >= 25 {
                (day - 24) as f64 * 3.0
            } else {
                0.0
            };
            Some((120.0 + wave + spike, opencode))
        })
        .collect();
    let mut report = daily(&values);
    report.period = UsagePeriod::Days30;
    report.complete = true;
    report.cost_by_type = CostByType {
        input: 7.37,
        output: 1040.88,
        cache_write: 1834.71,
        cache_read: 2770.93,
        agent_reported: 0.0,
    };
    report
}

fn window_at(
    report: &UsageReport,
    width: usize,
    height: usize,
) -> (AppWindow, Vec<slint::Rgb8Pixel>) {
    let window = fresh_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    push_limits(&handle, &limit_groups(), clock());
    state(&window).set_loading(false);
    state(&window).set_requested_period(period_index(report.period));
    render(&window, report);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(
        width as u32,
        height as u32,
    );
    (window, buffer)
}

fn brightness(pixel: &slint::Rgb8Pixel) -> u8 {
    pixel.r.max(pixel.g).max(pixel.b)
}

const SCREEN_WIDTH: u32 = (712 + SIDEBAR) as u32;
const SCREEN_HEIGHT: u32 = 620;
const CHART_HEIGHT: f32 = 150.0;

fn attached(report: &UsageReport, tab: i32) -> (AppWindow, Rc<UsagePanel>) {
    let window = open_window();
    let handle = usage_handle();
    handle.lock().unwrap().window = Some(window.as_weak());
    let panel = UsagePanel::new(handle.clone());
    panel.attach(&window);
    state(&window).set_tab(tab);
    state(&window).set_period(period_index(report.period));
    state(&window).set_requested_period(period_index(report.period));
    deliver(&handle, report.clone());
    (window, panel)
}

fn pointer_to(window: &AppWindow, (x, y): (f32, f32)) {
    let position = slint::LogicalPosition::new(x, y);
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
}

fn over_point(window: &AppWindow, index: usize, count: usize) -> (f32, f32) {
    let share = index as f32 / (count - 1) as f32;
    let width = window.get_chart_width();
    (
        window.get_chart_x() + (share * width).clamp(2.0, width - 2.0),
        window.get_chart_y() + CHART_HEIGHT / 2.0,
    )
}

fn with_agents(count: usize, mut report: UsageReport) -> UsageReport {
    let agents = report.providers.iter().cycle().take(count);
    report.providers = agents.cloned().collect();
    report
}

fn ridge_report() -> UsageReport {
    let values: Vec<Option<(f64, f64)>> = (0..30)
        .map(|day| Some((560.0 + 40.0 * (day as f64 * 0.5).sin(), 20.0)))
        .collect();
    let mut report = daily(&values);
    report.period = UsagePeriod::Days30;
    report
}

fn plain_snapshot() -> IslandSnapshot {
    IslandSnapshot {
        period: magic_island_domain::period::Period::default(),
        collapsed: Collapsed::Idle { usd: Some(0.0) },
        live_tokens_per_second: None,
        combined: None,
        rows: Vec::new(),
        machines: Vec::new(),
        limit_groups: Vec::new(),
        own_machine: None,
        other_limits: Vec::new(),
        rings: LimitRings::default(),
        today_usd: 12.5,
        week_usd: 120.0,
        month_usd: Some(1200.0),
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
