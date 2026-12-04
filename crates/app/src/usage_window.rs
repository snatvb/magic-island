use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use agent_island_core::island::LimitBar;
use agent_island_core::limits::LimitKind;
use agent_island_core::money::format_usd;
use agent_island_core::session::Provider;
use agent_island_core::usage::{ProviderUsage, UsagePeriod, UsagePoint, UsageReport};
use chrono::{DateTime, NaiveDateTime, Utc};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::NORMAL_WINDOW;
use crate::bridge::{LOW_LEFT, bar_kind, format_reset, shown_left, token_amount};
use crate::data::DataEvent;
use crate::placement::paint_title_bar_once_created;
use crate::{ChartLayer, Theme, UsageAgent, UsageEntry, UsageLimit, UsageType, UsageWindow};

pub const PERIODS: [UsagePeriod; 3] = [
    UsagePeriod::Hours24,
    UsagePeriod::Days7,
    UsagePeriod::Days30,
];
pub const CHART_WIDTH: f64 = 346.0;
pub const CHART_HEIGHT: f64 = 150.0;

pub(crate) struct Palette {
    claude: slint::Color,
    opencode: slint::Color,
    types: [slint::Color; 5],
}

#[derive(Default)]
pub struct UsageShared {
    window: Option<slint::Weak<UsageWindow>>,
    report: Option<UsageReport>,
    limits: Vec<UsageLimit>,
}

pub type UsageHandle = Arc<Mutex<UsageShared>>;

pub fn usage_handle() -> UsageHandle {
    Arc::new(Mutex::new(UsageShared::default()))
}

pub struct UsagePanel {
    handle: UsageHandle,
    sender: RefCell<Option<Sender<DataEvent>>>,
}

impl UsagePanel {
    pub fn new(handle: UsageHandle) -> Rc<UsagePanel> {
        Rc::new(UsagePanel {
            handle,
            sender: RefCell::new(None),
        })
    }

    pub fn attach_sender(&self, sender: Sender<DataEvent>) {
        *self.sender.borrow_mut() = Some(sender);
    }

    pub fn open(self: &Rc<Self>, slot: &RefCell<Option<UsageWindow>>) {
        if slot.borrow().is_none() {
            NORMAL_WINDOW.store(true, Ordering::Relaxed);
            let created = UsageWindow::new();
            NORMAL_WINDOW.store(false, Ordering::Relaxed);
            match created {
                Ok(window) => {
                    self.attach(&window);
                    let theme = window.global::<Theme>();
                    paint_title_bar_once_created(
                        &window,
                        theme.get_ground(),
                        theme.get_label(),
                        theme.get_separator(),
                    );
                    *slot.borrow_mut() = Some(window);
                }
                Err(error) => {
                    eprintln!("usage: {error}");
                    return;
                }
            }
        }
        if let Some(window) = slot.borrow().as_ref() {
            let _ = window.show();
            let limits = {
                let mut shared = self.handle.lock().unwrap();
                shared.window = Some(window.as_weak());
                shared.limits.clone()
            };
            window.set_limits(model(limits));
            self.request(window);
        }
    }

    fn attach(self: &Rc<Self>, window: &UsageWindow) {
        let for_period = Rc::clone(self);
        window.on_period_chosen(move |index| {
            let Some(window) = for_period.window() else {
                return;
            };
            window.set_period(index);
            for_period.request(&window);
        });
        let for_tab = Rc::clone(self);
        window.on_tab_chosen(move |tab| {
            let Some(window) = for_tab.window() else {
                return;
            };
            window.set_tab(tab);
            for_tab.render_current(&window);
        });
        let for_breakdown = Rc::clone(self);
        window.on_breakdown_chosen(move |choice| {
            let Some(window) = for_breakdown.window() else {
                return;
            };
            window.set_breakdown_choice(choice);
            for_breakdown.render_current(&window);
        });
        let for_hover = Rc::clone(self);
        window.on_hovered_at(move |x| {
            let Some(window) = for_hover.window() else {
                return;
            };
            for_hover.hover(&window, f64::from(x));
        });
    }

    fn window(&self) -> Option<UsageWindow> {
        self.handle
            .lock()
            .unwrap()
            .window
            .as_ref()
            .and_then(slint::Weak::upgrade)
    }

    fn request(&self, window: &UsageWindow) {
        window.set_requested_period(window.get_period());
        window.set_loading(true);
        window.set_hovered(false);
        if let Some(sender) = self.sender.borrow().as_ref() {
            let _ = sender.send(DataEvent::UsageRequested(
                PERIODS[window.get_period().clamp(0, 2) as usize],
            ));
        }
    }

    fn render_current(&self, window: &UsageWindow) {
        let report = self.handle.lock().unwrap().report.clone();
        if let Some(report) = report {
            render(window, &report);
        }
    }

    fn hover(&self, window: &UsageWindow, share: f64) {
        let shared = self.handle.lock().unwrap();
        let Some(report) = shared.report.as_ref() else {
            return;
        };
        let count = report.points.len();
        let index = hover_index(share, count);
        window.set_hovered(index >= 0);
        window.set_marker_share(point_share(index.max(0) as usize, count));
        window.set_tooltip(SharedString::from(
            tooltip(report, index, window.get_tab() == 1).as_str(),
        ));
    }
}

pub fn push_limits(handle: &UsageHandle, bars: &[LimitBar], now: DateTime<Utc>) {
    let mut shared = handle.lock().unwrap();
    shared.limits = limit_rows(bars, now);
    if let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) {
        window.set_limits(model(shared.limits.clone()));
    }
}

fn limit_rows(bars: &[LimitBar], now: DateTime<Utc>) -> Vec<UsageLimit> {
    bars.iter()
        .map(|bar| {
            let name = limit_name(&bar.kind);
            let resets = format_reset(bar.resets_at - now);
            let left = shown_left(100.0 - bar.remaining_percent);
            let refill = format!("+{} % in {resets}", 100.0 - left);
            UsageLimit {
                name: SharedString::from(name.as_str()),
                caption: SharedString::from(format!("{name} · ↻ {resets}").as_str()),
                left_line: SharedString::from(format!("{left} % left · {refill}").as_str()),
                percent: SharedString::from(format!("{left} %").as_str()),
                refill: SharedString::from(format!("↻ {refill}").as_str()),
                inside: SharedString::from(format!("Claude {left} %").as_str()),
                resets: SharedString::from(resets.as_str()),
                remaining: bar.remaining_percent as f32,
                time_left: bar.time_left_percent as f32,
                kind: bar_kind(&bar.kind),
                low: left <= LOW_LEFT,
            }
        })
        .collect()
}

fn limit_name(kind: &LimitKind) -> String {
    match kind {
        LimitKind::FiveHour => "5 h".to_string(),
        LimitKind::SevenDay => "Week".to_string(),
        LimitKind::SevenDayModel(name) => format!("Week · {}", capitalised(name)),
    }
}

fn capitalised(name: &str) -> String {
    let mut characters = name.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

pub fn deliver(handle: &UsageHandle, report: UsageReport) {
    let mut shared = handle.lock().unwrap();
    let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) else {
        return;
    };
    if period_index(report.period) != window.get_requested_period() {
        return;
    }
    shared.report = Some(report.clone());
    window.set_loading(false);
    window.set_hovered(false);
    window.set_scroll_y(0.0);
    render(&window, &report);
}

fn render(window: &UsageWindow, report: &UsageReport) {
    let tokens = window.get_tab() == 1;
    let prefix = if report.complete { "" } else { "≥" };
    let total = if tokens {
        token_amount(report.work_tokens)
    } else {
        let money = format_usd(report.usd);
        format!("{prefix}{money}")
    };
    window.set_total(SharedString::from(total.as_str()));
    window.set_note(SharedString::from(
        if !report.complete && report.period != UsagePeriod::Hours24 {
            "Some days are not stored yet, so this is a lower bound."
        } else {
            ""
        },
    ));
    window.set_period_caption(SharedString::from(period_caption(report.period)));
    window.set_chart_title(SharedString::from(chart_title(report.period, tokens)));
    window.set_types_title(SharedString::from(if tokens {
        "Tokens by type"
    } else {
        "Cost by type"
    }));
    let colours = palette(window);
    window.set_agents(model(agent_rows(report, tokens, &colours)));
    window.set_layers(model(chart_layers(report, tokens, &colours)));
    let axis = axis_max(report, tokens);
    window.set_axis_top(SharedString::from(axis_amount(axis, tokens).as_str()));
    window.set_axis_mid(SharedString::from(axis_amount(axis / 2.0, tokens).as_str()));
    let labels = x_labels(report);
    window.set_x_left(SharedString::from(labels.0.as_str()));
    window.set_x_middle(SharedString::from(labels.1.as_str()));
    window.set_x_right(SharedString::from(labels.2.as_str()));
    window.set_totals(model(totals_rows(report)));
    window.set_types(model(type_rows(report, tokens, &colours)));
    window.set_breakdown(model(breakdown_rows(
        report,
        window.get_breakdown_choice() == 0,
        tokens,
        &colours,
    )));
}

pub(crate) fn period_index(period: UsagePeriod) -> i32 {
    match period {
        UsagePeriod::Hours24 => 0,
        UsagePeriod::Days7 => 1,
        UsagePeriod::Days30 => 2,
    }
}

fn period_caption(period: UsagePeriod) -> &'static str {
    match period {
        UsagePeriod::Hours24 => "Last 24 hours",
        UsagePeriod::Days7 => "Last 7 days",
        UsagePeriod::Days30 => "Last 30 days",
    }
}

fn chart_title(period: UsagePeriod, tokens: bool) -> &'static str {
    match (period, tokens) {
        (UsagePeriod::Hours24, false) => "Hourly cost",
        (UsagePeriod::Hours24, true) => "Hourly tokens",
        (_, false) => "Daily cost",
        (_, true) => "Daily tokens",
    }
}

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::OpenCode => "OpenCode",
    }
}

fn provider_colour(palette: &Palette, provider: Provider) -> slint::Color {
    match provider {
        Provider::Claude => palette.claude,
        Provider::OpenCode => palette.opencode,
    }
}

fn palette(window: &UsageWindow) -> Palette {
    let theme = window.global::<Theme>();
    Palette {
        claude: theme.get_claude(),
        opencode: theme.get_blue(),
        types: [
            theme.get_speed(),
            theme.get_green(),
            theme.get_purple(),
            theme.get_orange(),
            theme.get_secondary(),
        ],
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(items)))
}

fn entry(
    leading: &str,
    amount: &str,
    share: &str,
    tokens: &str,
    ink: slint::Color,
    dotted: bool,
) -> UsageEntry {
    UsageEntry {
        leading: SharedString::from(leading),
        amount: SharedString::from(amount),
        share: SharedString::from(share),
        tokens: SharedString::from(tokens),
        colour: ink,
        dotted,
    }
}

fn value(usage: &ProviderUsage, tokens: bool) -> f64 {
    if tokens {
        usage.work_tokens as f64
    } else {
        usage.usd
    }
}

fn point_values(point: &UsagePoint, tokens: bool) -> Option<[f64; 2]> {
    let providers = point.providers.as_ref()?;
    let used = |provider: Provider| {
        providers
            .iter()
            .find(|usage| usage.provider == provider)
            .map(|usage| value(usage, tokens))
            .unwrap_or_default()
    };
    let claude = used(Provider::Claude);
    Some([claude, claude + used(Provider::OpenCode)])
}

pub(crate) fn axis_max(report: &UsageReport, tokens: bool) -> f64 {
    let top = report
        .points
        .iter()
        .filter_map(|point| point_values(point, tokens))
        .map(|stacked| stacked[1])
        .fold(0.0f64, f64::max);
    if top <= 0.0 {
        return 1.0;
    }
    let scale = 10f64.powf(top.log10().floor());
    let mantissa = top / scale;
    let nice = if mantissa <= 1.0 {
        1.0
    } else if mantissa <= 2.0 {
        2.0
    } else if mantissa <= 5.0 {
        5.0
    } else {
        10.0
    };
    nice * scale
}

fn amount(value: f64, tokens: bool) -> String {
    if tokens {
        token_amount(value.max(0.0).round() as u64)
    } else {
        format_usd(value)
    }
}

fn axis_amount(value: f64, tokens: bool) -> String {
    if tokens {
        token_amount(value.max(0.0).round() as u64)
    } else if value >= 1.0 {
        format!("${value:.0}")
    } else {
        format_usd(value)
    }
}

fn point_x(index: usize, count: usize) -> f64 {
    if count < 2 {
        return 0.0;
    }
    index as f64 * CHART_WIDTH / (count - 1) as f64
}

fn stack_y(value: f64, axis: f64) -> f64 {
    CHART_HEIGHT - value / axis * CHART_HEIGHT
}

pub(crate) fn chart_layers(
    report: &UsageReport,
    tokens: bool,
    palette: &Palette,
) -> Vec<ChartLayer> {
    let count = report.points.len();
    if count == 0 {
        return Vec::new();
    }
    let axis = axis_max(report, tokens);
    let stacked: Vec<Option<[f64; 2]>> = report
        .points
        .iter()
        .map(|point| point_values(point, tokens))
        .collect();
    let mut layers = Vec::new();
    for layer in 0..2 {
        let mut fill = String::new();
        let mut stroke = String::new();
        let mut run: Vec<(f64, f64)> = Vec::new();
        let mut bottom: Vec<(f64, f64)> = Vec::new();
        let mut stroke_run: Vec<(f64, f64)> = Vec::new();
        for (index, values) in stacked.iter().enumerate() {
            match values {
                Some(values) => {
                    let x = point_x(index, count);
                    let lower = if layer == 0 { 0.0 } else { values[0] };
                    let top = stack_y(values[layer], axis);
                    run.push((x, top));
                    bottom.push((x, stack_y(lower, axis)));
                    if stack_y(lower, axis) - top >= 1.0 {
                        stroke_run.push((x, top));
                    } else {
                        close_stroke(&mut stroke, &stroke_run);
                        stroke_run.clear();
                    }
                }
                None => {
                    close_run(&mut fill, &run, &bottom);
                    close_stroke(&mut stroke, &stroke_run);
                    run.clear();
                    bottom.clear();
                    stroke_run.clear();
                }
            }
        }
        close_run(&mut fill, &run, &bottom);
        close_stroke(&mut stroke, &stroke_run);
        fill.push_str(&dots(&stacked, layer, axis, count));
        if fill.is_empty() {
            continue;
        }
        layers.push(ChartLayer {
            fill_commands: SharedString::from(fill.as_str()),
            stroke_commands: SharedString::from(stroke.as_str()),
            colour: if layer == 0 {
                palette.claude
            } else {
                palette.opencode
            },
        });
    }
    layers
}

fn dots(stacked: &[Option<[f64; 2]>], layer: usize, axis: f64, count: usize) -> String {
    let top = |index: usize| {
        stacked
            .get(index)
            .copied()
            .flatten()
            .map_or(0.0, |values| values[layer])
    };
    let mut out = String::new();
    for (index, values) in stacked.iter().enumerate() {
        let Some(height) = values
            .map(|values| values[layer])
            .filter(|height| *height > 0.0)
        else {
            continue;
        };
        let alone_left = index == 0 || top(index - 1) <= 0.0;
        let alone_right = index + 1 == count || top(index + 1) <= 0.0;
        if !(alone_left && alone_right) {
            continue;
        }
        let x = point_x(index, count);
        let y = stack_y(height, axis);
        out.push_str(&format!(
            " M{:.1},{:.1} A2.5,2.5 0 1 0 {:.1},{:.1} A2.5,2.5 0 1 0 {:.1},{:.1} Z",
            x - 2.5,
            y,
            x + 2.5,
            y,
            x - 2.5,
            y
        ));
    }
    out
}

fn close_run(fill: &mut String, run: &[(f64, f64)], bottom: &[(f64, f64)]) {
    if run.is_empty() {
        return;
    }
    fill.push_str(&line(run));
    fill.push_str(&chain(
        run[run.len() - 1],
        &bottom.iter().rev().copied().collect::<Vec<_>>(),
    ));
    fill.push_str(" Z");
}

fn close_stroke(stroke: &mut String, run: &[(f64, f64)]) {
    if !run.is_empty() {
        stroke.push_str(&line(run));
    }
}

fn line(points: &[(f64, f64)]) -> String {
    let Some(&(x, y)) = points.first() else {
        return String::new();
    };
    let mut out = format!("M{x:.1},{y:.1}");
    out.push_str(&chain((x, y), &points[1..]));
    out
}

fn chain(from: (f64, f64), points: &[(f64, f64)]) -> String {
    let mut out = String::new();
    let mut current = from;
    for &(x, y) in points {
        let middle = (current.0 + x) / 2.0;
        let from_y = current.1;
        out.push_str(&format!(
            " C{middle:.1},{from_y:.1} {middle:.1},{y:.1} {x:.1},{y:.1}"
        ));
        current = (x, y);
    }
    out
}

pub(crate) fn hover_index(share: f64, count: usize) -> i32 {
    if count == 0 {
        return -1;
    }
    if count == 1 {
        return 0;
    }
    ((share * (count - 1) as f64).round() as i32).clamp(0, count as i32 - 1)
}

fn point_share(index: usize, count: usize) -> f32 {
    if count < 2 {
        return 0.0;
    }
    (index as f64 / (count - 1) as f64) as f32
}

pub(crate) fn tooltip(report: &UsageReport, index: i32, tokens: bool) -> String {
    if index < 0 {
        return String::new();
    }
    let Some(point) = report.points.get(index as usize) else {
        return String::new();
    };
    let Some(providers) = point.providers.as_ref() else {
        return String::new();
    };
    let mut out = stamp(point.start_local, report.period);
    for usage in providers {
        out.push_str(&format!(
            " · {} {}",
            provider_name(usage.provider),
            amount(value(usage, tokens), tokens)
        ));
    }
    out
}

fn stamp(start: NaiveDateTime, period: UsagePeriod) -> String {
    match period {
        UsagePeriod::Hours24 => start.format("%b %-d %H:%M").to_string(),
        _ => start.format("%b %-d").to_string(),
    }
}

fn x_labels(report: &UsageReport) -> (String, String, String) {
    let label = |point: &UsagePoint| match report.period {
        UsagePeriod::Hours24 => point.start_local.format("%H:00").to_string(),
        _ => point.start_local.format("%b %-d").to_string(),
    };
    (
        report.points.first().map(label).unwrap_or_default(),
        report
            .points
            .get(report.points.len() / 2)
            .map(label)
            .unwrap_or_default(),
        report.points.last().map(label).unwrap_or_default(),
    )
}

fn share_value(part: u64, total: u64) -> f64 {
    if total > 0 {
        part as f64 / total as f64 * 100.0
    } else {
        0.0
    }
}

fn percent(value: f64) -> String {
    format!("{value:.1} %")
}

fn agent_rows(report: &UsageReport, tokens: bool, palette: &Palette) -> Vec<UsageAgent> {
    report
        .providers
        .iter()
        .map(|share| {
            let money = format_usd(share.usd);
            let count = token_amount(share.work_tokens);
            let usage_percent = percent(if tokens {
                share_value(share.work_tokens, report.work_tokens)
            } else {
                share.share_percent
            });
            UsageAgent {
                name: SharedString::from(provider_name(share.provider)),
                amount: SharedString::from(if tokens { &count } else { &money }.as_str()),
                secondary: SharedString::from(
                    if tokens {
                        format!("{usage_percent} · {money}")
                    } else {
                        format!("{usage_percent} · {count} tokens")
                    }
                    .as_str(),
                ),
                colour: provider_colour(palette, share.provider),
            }
        })
        .collect()
}

fn totals_rows(report: &UsageReport) -> Vec<UsageEntry> {
    [
        ("Input", report.tokens.input),
        ("Output", report.tokens.output),
        ("Cache write", report.tokens.cache_write),
        ("Cache read", report.tokens.cache_read),
    ]
    .into_iter()
    .map(|(label, tokens)| {
        entry(
            label,
            &token_amount(tokens),
            "",
            "",
            slint::Color::from_rgb_u8(0, 0, 0),
            false,
        )
    })
    .collect()
}

fn type_rows(report: &UsageReport, tokens: bool, palette: &Palette) -> Vec<UsageType> {
    let parts: Vec<(&str, f64)> = if tokens {
        vec![
            ("Input", report.tokens.input as f64),
            ("Cache read", report.tokens.cache_read as f64),
            ("Cache write", report.tokens.cache_write as f64),
            ("Output", report.tokens.output as f64),
        ]
    } else {
        vec![
            ("Input", report.cost_by_type.input),
            ("Cache read", report.cost_by_type.cache_read),
            ("Cache write", report.cost_by_type.cache_write),
            ("Output", report.cost_by_type.output),
            ("Priced by agent", report.cost_by_type.agent_reported),
        ]
    };
    let total = parts.iter().map(|(_, part)| *part).sum::<f64>();
    parts
        .into_iter()
        .enumerate()
        .filter(|(_, (_, part))| *part > 0.0)
        .map(|(index, (label, part))| UsageType {
            label: SharedString::from(label),
            amount: SharedString::from(
                if tokens {
                    token_amount(part.round() as u64)
                } else {
                    format_usd(part)
                }
                .as_str(),
            ),
            fraction: if total > 0.0 {
                (part / total) as f32
            } else {
                0.0
            },
            colour: palette.types[index],
        })
        .collect()
}

fn breakdown_rows(
    report: &UsageReport,
    by_model: bool,
    tokens: bool,
    palette: &Palette,
) -> Vec<UsageEntry> {
    if by_model {
        return report
            .models
            .iter()
            .map(|share| {
                let money = format_usd(share.usd);
                let count = token_amount(share.work_tokens);
                let share_text = percent(if tokens {
                    share_value(share.work_tokens, report.work_tokens)
                } else {
                    share.share_percent
                });
                entry(
                    &share.label,
                    if tokens { &count } else { &money },
                    &share_text,
                    if tokens { &money } else { &count },
                    provider_colour(palette, share.provider),
                    true,
                )
            })
            .collect();
    }
    report
        .breakdown
        .iter()
        .map(|day| {
            let money = format_usd(day.usd);
            let count = token_amount(day.work_tokens);
            entry(
                &stamp(day.start_local, report.period),
                if tokens { &count } else { &money },
                "",
                if tokens { &money } else { &count },
                slint::Color::from_rgb_u8(0, 0, 0),
                false,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::IslandWindow;
    use crate::bridge;
    use agent_island_core::island::{Collapsed, IslandSnapshot, LimitRings};
    use agent_island_core::limits::{LimitKind, PaceVerdict};
    use agent_island_core::settings::{SharePeriod, ShareRings};
    use agent_island_core::usage::{CostByType, ModelShare, ProviderShare, TimeShare, TokenTotals};
    use slint::Model;
    use std::collections::BTreeSet;

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn used(provider: Provider, usd: f64, work_tokens: u64) -> ProviderUsage {
        ProviderUsage {
            provider,
            usd,
            work_tokens,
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
            usd: 5610.51,
            work_tokens: 330_012_345,
            providers: vec![
                ProviderShare {
                    provider: Provider::Claude,
                    usd: 5610.20,
                    work_tokens: 330_000_000,
                    share_percent: 99.995,
                },
                ProviderShare {
                    provider: Provider::OpenCode,
                    usd: 0.31,
                    work_tokens: 12_345,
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
            models: vec![
                ModelShare {
                    label: "opus".to_string(),
                    provider: Provider::Claude,
                    usd: 5610.20,
                    work_tokens: 330_000_000,
                    share_percent: 99.995,
                },
                ModelShare {
                    label: "qwen".to_string(),
                    provider: Provider::OpenCode,
                    usd: 0.31,
                    work_tokens: 12_345,
                    share_percent: 0.0055,
                },
            ],
            breakdown: vec![
                TimeShare {
                    start: utc("2026-11-29T00:00:00Z"),
                    start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                    usd: 5200.31,
                    work_tokens: 300_012_345,
                },
                TimeShare {
                    start: utc("2026-11-27T00:00:00Z"),
                    start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                    usd: 410.20,
                    work_tokens: 30_000_000,
                },
            ],
        }
    }

    fn fresh_window() -> UsageWindow {
        crate::test_platform::install();
        UsageWindow::new().expect("usage window on the software platform")
    }

    fn shown(report: UsageReport) -> UsageWindow {
        let window = fresh_window();
        window.set_requested_period(period_index(report.period));
        render(&window, &report);
        window
    }

    fn colours() -> Palette {
        palette(&fresh_window())
    }

    #[test]
    fn the_area_closes_to_the_baseline_and_the_line_skips_the_closing() {
        let layers = chart_layers(&report(), false, &colours());
        let claude = &layers[0];
        assert!(claude.fill_commands.as_str().starts_with('M'));
        assert!(claude.fill_commands.as_str().ends_with('Z'));
        assert!(
            claude.fill_commands.as_str().contains("150.0"),
            "{}",
            claude.fill_commands
        );
        assert!(claude.stroke_commands.as_str().contains("M346.0,72.0"));
        assert!(!claude.stroke_commands.as_str().contains('Z'));
        assert_eq!(layers.len(), 2);
    }

    #[test]
    fn an_unknown_point_splits_the_area_into_two_closed_segments() {
        let layers = chart_layers(&report(), false, &colours());
        let moves = layers[0].fill_commands.as_str().matches('M').count();
        let closes = layers[0].fill_commands.as_str().matches('Z').count();
        assert_eq!(
            moves, 4,
            "two runs and two end dots expected: {}",
            layers[0].fill_commands
        );
        assert_eq!(
            closes, 4,
            "two runs and two end dots expected: {}",
            layers[0].fill_commands
        );
    }

    #[test]
    fn a_point_alone_between_unknown_neighbours_is_drawn_as_a_dot() {
        let mut alone = report();
        alone.points = vec![
            UsagePoint {
                start: utc("2026-11-28T00:00:00Z"),
                start_local: utc("2026-11-28T00:00:00Z").naive_utc(),
                providers: None,
            },
            UsagePoint {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                providers: Some(vec![used(Provider::Claude, 3.0, 30_000)]),
            },
            UsagePoint {
                start: utc("2026-11-30T00:00:00Z"),
                start_local: utc("2026-11-30T00:00:00Z").naive_utc(),
                providers: None,
            },
        ];
        let layers = chart_layers(&alone, false, &colours());
        assert_eq!(layers.len(), 2, "the Claude layer vanishes with its point");
        assert!(
            layers[0].fill_commands.as_str().contains("A2.5,2.5"),
            "no dot at the isolated point: {}",
            layers[0].fill_commands
        );
        assert_eq!(
            layers[0].fill_commands.as_str().matches("A2.5,2.5").count(),
            2
        );
    }

    #[test]
    fn every_colour_comes_from_the_theme() {
        let window = fresh_window();
        let theme = window.global::<Theme>();
        assert_eq!(
            theme.get_claude(),
            slint::Color::from_rgb_u8(0xd9, 0x77, 0x57),
            "the Theme drifted off the reviewed Claude colour"
        );
        let colours = palette(&window);
        let layers = chart_layers(&report(), false, &colours);
        assert_eq!(layers[0].colour, theme.get_claude(), "the Claude layer");
        assert_eq!(layers[1].colour, theme.get_blue(), "the OpenCode layer");
        let agents = agent_rows(&report(), false, &colours);
        assert_eq!(agents[0].colour, theme.get_claude(), "the Claude dot");
        assert_eq!(agents[1].colour, theme.get_blue(), "the OpenCode dot");
        let types = type_rows(&report(), false, &colours);
        assert_eq!(types[0].colour, theme.get_speed(), "input");
        assert_eq!(types[1].colour, theme.get_green(), "cache read");
        assert_eq!(types[2].colour, theme.get_purple(), "cache write");
        assert_eq!(types[3].colour, theme.get_orange(), "output");
        assert_eq!(types[4].colour, theme.get_secondary(), "priced by agent");
    }

    #[test]
    fn the_lower_bound_note_appears_only_for_day_periods() {
        let hourly = shown(UsageReport {
            period: UsagePeriod::Hours24,
            ..report()
        });
        assert_eq!(
            hourly.get_note().to_string(),
            "",
            "an hours window must not warn about unstored days"
        );
        assert_eq!(
            shown(report()).get_note().to_string(),
            "Some days are not stored yet, so this is a lower bound."
        );
    }

    #[test]
    fn the_breakdown_shares_use_the_one_decimal_percent_format() {
        let window = shown(report());
        let opus = window.get_breakdown().row_data(0).expect("the opus row");
        assert_eq!(opus.share.to_string(), "100.0 %");
        let qwen = window.get_breakdown().row_data(1).expect("the qwen row");
        assert_eq!(qwen.share.to_string(), "0.0 %");
        window.set_tab(1);
        render(&window, &report());
        let opus = window.get_breakdown().row_data(0).expect("the opus row");
        assert_eq!(
            opus.share.to_string(),
            "100.0 %",
            "token shares must read like money shares"
        );
    }

    #[test]
    fn the_axis_labels_and_tooltip_follow_the_local_start_of_a_point() {
        let local_midnight = chrono::NaiveDate::from_ymd_opt(2026, 12, 4)
            .expect("a day")
            .and_hms_opt(0, 0, 0)
            .expect("midnight");
        let mut report = report();
        report.points = vec![UsagePoint {
            start: utc("2026-12-03T21:00:00Z"),
            start_local: local_midnight,
            providers: Some(vec![used(Provider::Claude, 1.0, 1_000)]),
        }];
        let window = shown(report.clone());
        assert_eq!(window.get_x_left().to_string(), "Dec 4");
        assert_eq!(window.get_x_right().to_string(), "Dec 4");
        assert_eq!(
            tooltip(&report, 0, false),
            "Dec 4 · Claude $1.00",
            "the tooltip must name the local day, not the UTC one"
        );
    }

    #[test]
    fn the_chart_fills_its_column_and_the_last_point_is_drawn_at_its_edge() {
        let window = shown(report());
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let chart_x = window.get_chart_x();
        let chart_width = window.get_chart_width();
        assert!(
            chart_x + chart_width >= 674.0,
            "the chart ends at {} instead of the column edge before the scroll bar",
            chart_x + chart_width
        );
        let chart_x = chart_x.round() as usize;
        let chart_y = window.get_chart_y().round() as usize;
        let right = (chart_x + chart_width.round() as usize) - 2;
        let drawn_at_the_edge = ((chart_y + 2)..(chart_y + 148)).any(|y| {
            let pixel = &buffer[y * 712 + right];
            pixel.r.max(pixel.g).max(pixel.b) > 60
        });
        assert!(
            drawn_at_the_edge,
            "nothing is drawn at the right edge of the widened chart"
        );
    }

    #[test]
    fn the_hover_index_picks_the_nearest_point() {
        assert_eq!(hover_index(0.0, 3), 0);
        assert_eq!(hover_index(-0.2, 3), 0);
        assert_eq!(hover_index(0.5, 3), 1);
        assert_eq!(hover_index(1.0, 3), 2);
        assert_eq!(hover_index(1.8, 3), 2);
        assert_eq!(hover_index(0.4, 1), 0);
        assert_eq!(hover_index(0.4, 0), -1);
    }

    #[test]
    fn the_tooltip_names_the_day_and_each_agent_amount() {
        assert_eq!(
            tooltip(&report(), 2, false),
            "Nov 29 · Claude $5200.00 · OpenCode $0.31"
        );
        assert_eq!(
            tooltip(&report(), 2, true),
            "Nov 29 · Claude 300M · OpenCode 12k"
        );
        assert_eq!(tooltip(&report(), 1, false), "");
        assert_eq!(tooltip(&report(), -1, false), "");
    }

    #[test]
    fn the_total_agents_and_totals_come_from_the_report() {
        let window = shown(report());
        assert_eq!(window.get_total().to_string(), "≥$5610.51");
        assert_eq!(window.get_period_caption().to_string(), "Last 7 days");
        assert_eq!(window.get_chart_title().to_string(), "Daily cost");
        assert_eq!(window.get_agents().row_count(), 2);
        let first = window.get_agents().row_data(0).expect("the Claude row");
        assert_eq!(first.name.to_string(), "Claude");
        assert_eq!(first.amount.to_string(), "$5610.20");
        assert_eq!(first.secondary.to_string(), "100.0 % · 330M tokens");
        let second = window.get_agents().row_data(1).expect("the OpenCode row");
        assert_eq!(second.amount.to_string(), "$0.31");
        assert_eq!(second.secondary.to_string(), "0.0 % · 12k tokens");
        let amounts: Vec<String> = (0..window.get_totals().row_count())
            .map(|row| {
                window
                    .get_totals()
                    .row_data(row)
                    .expect("a total")
                    .amount
                    .to_string()
            })
            .collect();
        assert_eq!(amounts, ["4.2M", "311k", "180k", "5.0M"].map(String::from));
        assert_eq!(window.get_x_right().to_string(), "Nov 29");
    }

    #[test]
    fn the_tokens_tab_shows_work_tokens_instead_of_money() {
        let window = shown(report());
        window.set_tab(1);
        render(&window, &report());
        assert_eq!(window.get_total().to_string(), "330M");
        assert_eq!(window.get_chart_title().to_string(), "Daily tokens");
        assert_eq!(window.get_types_title().to_string(), "Tokens by type");
        assert_eq!(
            window
                .get_agents()
                .row_data(0)
                .expect("a row")
                .amount
                .to_string(),
            "330M"
        );
        assert_eq!(
            window
                .get_agents()
                .row_data(0)
                .expect("a row")
                .secondary
                .to_string(),
            "100.0 % · $5610.20"
        );
    }

    #[test]
    fn the_breakdown_switches_between_models_and_days() {
        let window = shown(report());
        let labels: Vec<String> = (0..window.get_breakdown().row_count())
            .map(|row| {
                window
                    .get_breakdown()
                    .row_data(row)
                    .expect("a row")
                    .leading
                    .to_string()
            })
            .collect();
        assert_eq!(labels, ["opus", "qwen"].map(String::from));
        let first = window.get_breakdown().row_data(0).expect("the first model");
        assert_eq!(first.amount.to_string(), "$5610.20");
        assert_eq!(first.tokens.to_string(), "330M");
        window.set_breakdown_choice(1);
        render(&window, &report());
        let days: Vec<String> = (0..window.get_breakdown().row_count())
            .map(|row| {
                window
                    .get_breakdown()
                    .row_data(row)
                    .expect("a row")
                    .leading
                    .to_string()
            })
            .collect();
        assert_eq!(days, ["Nov 29", "Nov 27"].map(String::from));
        assert_eq!(
            window
                .get_breakdown()
                .row_data(0)
                .expect("the newest day")
                .amount
                .to_string(),
            "$5200.31"
        );
    }

    fn lit_bands(
        buffer: &[slint::Rgb8Pixel],
        width: usize,
        height: usize,
        x0: usize,
        x1: usize,
    ) -> Vec<(usize, usize)> {
        let mut bands: Vec<(usize, usize)> = Vec::new();
        for y in 0..height {
            if !(x0..x1).any(|x| {
                let pixel = &buffer[y * width + x];
                pixel.r.max(pixel.g).max(pixel.b) > 60
            }) {
                continue;
            }
            match bands.last_mut() {
                Some(band) if y <= band.1 + 1 => band.1 = y,
                _ => bands.push((y, y)),
            }
        }
        bands
    }

    fn runs(
        y0: usize,
        y1: usize,
        x0: usize,
        x1: usize,
        lit: impl Fn(usize, usize) -> bool,
    ) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for x in x0..x1 {
            if !(y0..=y1).any(|y| lit(x, y)) {
                continue;
            }
            match out.last_mut() {
                Some(run) if x <= run.1 + 2 => run.1 = x,
                _ => out.push((x, x)),
            }
        }
        out
    }

    #[test]
    fn the_total_is_drawn_whole_inside_the_scroll_area() {
        let window = shown(report());
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let white = |x: usize, y: usize| {
            let p = &buffer[y * 712 + x];
            p.r > 200 && p.g > 200 && p.b > 200
        };
        let stray = (185..212).any(|y| (0..20).any(|x| white(x, y)));
        assert!(!stray, "text is painted inside the left padding");
        let first = runs(185, 212, 20, 260, white)
            .into_iter()
            .next()
            .expect("nothing is drawn in the total row");
        assert!(
            first.1 - first.0 >= 10,
            "the first glyph of the total is only {} px wide, so the dollar sign is cut off",
            first.1 - first.0
        );
    }

    #[test]
    fn the_agent_rows_carry_a_dot_in_their_colour() {
        let window = shown(report());
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let orange = |x: usize, y: usize| {
            let p = &buffer[y * 712 + x];
            p.r > 150 && p.g > 60 && p.g < 180 && p.b < 140
        };
        let stray = (220..310).any(|y| (0..20).any(|x| orange(x, y)));
        assert!(!stray, "the dot is painted inside the left padding");
        let dot = runs(220, 310, 20, 36, orange);
        assert!(
            !dot.is_empty(),
            "no orange dot left of the agent name in rows 220..310"
        );
        let report_with_models = report();
        window.set_breakdown_choice(1);
        render(&window, &report_with_models);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let has_dot = (420..620).any(|y| {
            (20..30).any(|x| {
                let p = &buffer[y * 712 + x];
                (p.r > 150 && p.g > 60 && p.g < 180 && p.b < 140)
                    || (p.b > 150 && p.b as i16 - p.r as i16 > 100)
            })
        });
        assert!(has_dot, "no agent-coloured dot left of the model names");
    }

    #[test]
    fn agent_names_are_drawn_not_elided_at_the_real_window_size() {
        let window = shown(report());
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let white = |x: usize, y: usize| {
            let pixel = &buffer[y * 712 + x];
            pixel.r > 200 && pixel.g > 200 && pixel.b > 200
        };
        let longest = runs(180, 360, 38, 100, white)
            .into_iter()
            .map(|(from, to)| to - from)
            .max()
            .unwrap_or(0);
        assert!(
            longest >= 35,
            "the longest white text run in the agent name column is {longest} px, so names are elided"
        );
    }

    #[test]
    fn the_agents_list_stays_packed_under_the_total_in_a_tall_window() {
        let mut report = report();
        report.complete = true;
        let window = fresh_window();
        window.set_loading(false);
        window.set_requested_period(period_index(report.period));
        render(&window, &report);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 1100);
        let bands: Vec<(usize, usize)> = lit_bands(&buffer, 712, 1100, 58, 78)
            .into_iter()
            .filter(|band| band.0 >= 180)
            .collect();
        assert!(
            bands.len() >= 3,
            "only {} text bands cross the agent-name column below the top bar",
            bands.len()
        );
        let total = bands[0];
        let first_agent = bands[2];
        assert!(
            first_agent.0.saturating_sub(total.1) <= 80,
            "the first agent row starts at y={} while the total ends at y={}",
            first_agent.0,
            total.1
        );
    }

    #[test]
    fn the_dominant_layers_line_is_drawn_in_its_own_colour() {
        let mut report = report();
        report.points[1].providers = Some(vec![
            used(Provider::Claude, 60.0, 4_000_000),
            used(Provider::OpenCode, 0.31, 12_345),
        ]);
        report.points[2].providers = Some(vec![used(Provider::Claude, 5200.00, 300_000_000)]);
        let window = shown(report);
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let chart_x = window.get_chart_x().round() as usize;
        let chart_y = window.get_chart_y().round() as usize;
        let chart_w = window.get_chart_width().round() as usize;
        let x = chart_x + chart_w - 4;
        let top = (chart_y + 2..chart_y + 140)
            .find(|&y| {
                let pixel = &buffer[y * 712 + x];
                let high = pixel.r.max(pixel.g).max(pixel.b);
                let low = pixel.r.min(pixel.g).min(pixel.b);
                high > 60 && high.saturating_sub(low) > 40
            })
            .expect("the chart stays empty");
        let pixel = &buffer[top * 712 + x];
        assert!(
            pixel.r > pixel.b,
            "the first lit pixel at x={x} is rgb({}, {}, {}), not the dominant layer's colour",
            pixel.r,
            pixel.g,
            pixel.b
        );
    }

    #[test]
    fn the_last_breakdown_row_is_reachable_by_scrolling() {
        let mut report = report();
        report.breakdown = (0..30)
            .map(|day| {
                let start = utc("2026-11-29T00:00:00Z") - chrono::Duration::days(day);
                TimeShare {
                    start_local: start.naive_utc(),
                    start,
                    usd: day as f64,
                    work_tokens: 1_000,
                }
            })
            .collect();
        let window = fresh_window();
        window.set_breakdown_choice(1);
        window.set_loading(false);
        window.set_requested_period(period_index(report.period));
        render(&window, &report);
        let before = crate::test_platform::render_last_window_to_buffer(712, 620);
        window.set_scroll_y(400.0);
        let after = crate::test_platform::render_last_window_to_buffer(712, 620);
        assert_ne!(before, after, "scrolling does not move the content");
        assert!(window.get_scroll_y() > 0.0, "the viewport does not scroll");
    }

    #[test]
    fn axis_labels_show_whole_dollars_and_compact_tokens() {
        let window = shown(report());
        assert_eq!(window.get_axis_top().to_string(), "$10000");
        assert_eq!(window.get_axis_mid().to_string(), "$5000");
        assert_eq!(axis_amount(0.25, false), "$0.25");
        assert_eq!(axis_amount(300_000_000.0, true), "300M");
    }

    #[test]
    fn model_dots_take_the_colour_of_their_agent() {
        let window = shown(report());
        let claude = window.get_breakdown().row_data(0).expect("the opus row");
        assert_eq!(claude.colour, window.global::<Theme>().get_claude());
        let opencode = window.get_breakdown().row_data(1).expect("the qwen row");
        assert_eq!(opencode.colour, window.global::<Theme>().get_blue());
    }

    #[test]
    fn the_agent_reported_type_appears_only_when_it_is_not_zero() {
        let window = shown(report());
        let labels: Vec<String> = (0..window.get_types().row_count())
            .map(|row| {
                window
                    .get_types()
                    .row_data(row)
                    .expect("a type")
                    .label
                    .to_string()
            })
            .collect();
        assert_eq!(
            labels,
            [
                "Input",
                "Cache read",
                "Cache write",
                "Output",
                "Priced by agent"
            ]
            .map(String::from)
        );
        let mut complete = report();
        complete.cost_by_type.agent_reported = 0.0;
        render(&window, &complete);
        assert_eq!(window.get_types().row_count(), 4);
    }

    #[test]
    fn a_stale_reply_for_an_old_period_is_ignored() {
        let window = fresh_window();
        window.set_period(0);
        window.set_requested_period(0);
        let handle = usage_handle();
        handle.lock().unwrap().window = Some(window.as_weak());
        deliver(&handle, report());
        assert!(
            window.get_loading(),
            "a stale reply must not end the spinner"
        );
        assert_eq!(window.get_agents().row_count(), 0);
        assert!(handle.lock().unwrap().report.is_none());
    }

    #[test]
    fn a_fresh_reply_ends_the_spinner_and_fills_the_chart() {
        let window = fresh_window();
        let handle = usage_handle();
        handle.lock().unwrap().window = Some(window.as_weak());
        let width = 712usize;
        let lit_in = |buffer: &[slint::Rgb8Pixel], x0: usize, x1: usize, y0: usize, y1: usize| {
            (y0..y1).any(|y| {
                (x0..x1).any(|x| {
                    let pixel = &buffer[y * width + x];
                    pixel.r.max(pixel.g).max(pixel.b) > 60
                })
            })
        };
        let before = crate::test_platform::render_last_window_to_buffer(712, 620);
        assert!(window.get_loading());
        assert_eq!(window.get_layers().row_count(), 0);
        assert!(
            lit_in(&before, 640, 700, 70, 110),
            "the spinner area stays dark while loading"
        );
        window.set_requested_period(period_index(UsagePeriod::Days7));
        deliver(&handle, report());
        assert!(!window.get_loading());
        assert_eq!(window.get_layers().row_count(), 2);
        let after = crate::test_platform::render_last_window_to_buffer(712, 620);
        assert!(
            !lit_in(&after, 640, 700, 70, 110),
            "the spinner still shows after the report arrived"
        );
        assert!(
            lit_in(&after, 120, 620, 240, 400),
            "the chart area stays empty after the report"
        );
    }

    #[test]
    fn number_columns_of_the_breakdown_share_one_right_edge() {
        let mut report = report();
        report.breakdown = vec![
            TimeShare {
                start: utc("2026-11-29T00:00:00Z"),
                start_local: utc("2026-11-29T00:00:00Z").naive_utc(),
                usd: 123.45,
                work_tokens: 100_000,
            },
            TimeShare {
                start: utc("2026-11-27T00:00:00Z"),
                start_local: utc("2026-11-27T00:00:00Z").naive_utc(),
                usd: 1.0,
                work_tokens: 999,
            },
        ];
        let window = fresh_window();
        window.set_breakdown_choice(1);
        window.set_loading(false);
        window.set_requested_period(period_index(report.period));
        render(&window, &report);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 760);
        let width = 712usize;
        let height = 760usize;
        let lit = |x: usize, y: usize| {
            let pixel = &buffer[y * width + x];
            pixel.r.max(pixel.g).max(pixel.b) > 60
        };
        let rows: Vec<usize> = (0..height)
            .filter(|&y| (0..width).any(|x| lit(x, y)))
            .collect();
        let mut bands: Vec<(usize, usize)> = Vec::new();
        for row in rows {
            match bands.last_mut() {
                Some(band) if row <= band.1 + 1 => band.1 = row,
                _ => bands.push((row, row)),
            }
        }
        assert!(bands.len() >= 3, "the window renders no text rows");
        let second_last = bands[bands.len() - 2];
        let last = bands[bands.len() - 1];
        let right_edge = |band: (usize, usize)| -> usize {
            (0..676)
                .rev()
                .find(|&x| (band.0..=band.1).any(|y| lit(x, y)))
                .unwrap_or(0)
        };
        let first = right_edge(second_last);
        let second = right_edge(last);
        assert!(
            (first as i64 - second as i64).abs() <= 2,
            "the number columns of the two rows end at x={first} and x={second}"
        );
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
            resets_at: utc(resets_at),
        }
    }

    fn limit_bars() -> Vec<LimitBar> {
        vec![
            bar(LimitKind::FiveHour, 89.0, 25.0, "2026-12-04T13:26:00Z"),
            bar(LimitKind::SevenDay, 64.0, 60.0, "2026-12-08T12:00:00Z"),
            bar(
                LimitKind::SevenDayModel("fable".to_string()),
                42.0,
                40.0,
                "2026-12-06T12:30:00Z",
            ),
        ]
    }

    fn window_with_limits(bars: &[LimitBar]) -> (UsageWindow, UsageHandle) {
        let window = fresh_window();
        let handle = usage_handle();
        handle.lock().unwrap().window = Some(window.as_weak());
        push_limits(&handle, bars, clock());
        (window, handle)
    }

    #[test]
    fn the_strip_shows_one_compact_item_per_limit_bar() {
        let (window, _) = window_with_limits(&limit_bars());
        let limits = window.get_limits();
        assert_eq!(limits.row_count(), 3);
        let five = limits.row_data(0).expect("the 5 h item");
        assert_eq!(five.name, "5 h");
        assert_eq!(five.caption, "5 h · ↻ 26m");
        assert_eq!(five.left_line, "89 % left · +11 % in 26m");
        assert_eq!(five.remaining, 89.0);
        assert_eq!(five.time_left, 25.0);
        assert!(!five.low);
        assert_eq!(limits.row_data(1).expect("the week item").name, "Week");
        let model = limits.row_data(2).expect("the model week item");
        assert_eq!(model.name, "Week · Fable");
        assert_eq!(model.percent, "42 %");
        assert_eq!(model.refill, "↻ +58 % in 1d 23h");
        assert_eq!(model.inside, "Claude 42 %");
        assert_eq!(model.resets, "1d 23h");
    }

    #[test]
    fn a_new_snapshot_updates_the_limits_of_the_open_window() {
        let (window, handle) = window_with_limits(&limit_bars());
        let mut drained = limit_bars();
        drained[0] = bar(LimitKind::FiveHour, 7.5, 20.0, "2026-12-04T14:05:00Z");
        push_limits(&handle, &drained, clock());
        let five = window.get_limits().row_data(0).expect("the 5 h item");
        assert_eq!(five.left_line, "8 % left · +92 % in 1h 5m");
        assert!(five.low, "8 % left must read as low");
    }

    #[test]
    fn the_strip_names_the_limits_as_not_known_yet() {
        let (window, _) = window_with_limits(&[]);
        assert_eq!(window.get_limits().row_count(), 0);
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let ink = (130..170).any(|y| {
            (20..160).any(|x| {
                let pixel = &buffer[y * 712 + x];
                pixel.r.max(pixel.g).max(pixel.b) > 60
            })
        });
        assert!(ink, "the strip shows no 'Limits not known yet' line");
    }

    #[test]
    fn the_strip_is_visible_above_the_content_at_the_real_size() {
        let window = shown(report());
        window.set_loading(false);
        let handle = usage_handle();
        handle.lock().unwrap().window = Some(window.as_weak());
        push_limits(&handle, &limit_bars(), clock());
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let orange = |x: usize, y: usize| {
            let pixel = &buffer[y * 712 + x];
            pixel.r > 200 && pixel.g > 100 && pixel.g < 200 && pixel.b < 90
        };
        let strip = (124..168).any(|y| (20..250).any(|x| orange(x, y)));
        assert!(strip, "the 5 h limit bar is not drawn in the strip");
        let white = |x: usize, y: usize| {
            let pixel = &buffer[y * 712 + x];
            pixel.r > 200 && pixel.g > 200 && pixel.b > 200
        };
        let content = (190..230).any(|y| (20..200).any(|x| white(x, y)));
        assert!(content, "the report content does not start below the strip");
    }

    #[test]
    fn the_limits_tab_draws_a_bar_per_limit_with_the_time_left_marker() {
        let (window, _) = window_with_limits(&limit_bars());
        window.set_tab(2);
        window.set_loading(false);
        let buffer = crate::test_platform::render_last_window_to_buffer(712, 620);
        let coloured = |x: usize, y: usize| {
            let pixel = &buffer[y * 712 + x];
            let top = pixel.r.max(pixel.g).max(pixel.b);
            let bottom = pixel.r.min(pixel.g).min(pixel.b);
            top > 90 && top.saturating_sub(bottom) > 40
        };
        let white = |x: usize, y: usize| {
            let pixel = &buffer[y * 712 + x];
            pixel.r > 235 && pixel.g > 235 && pixel.b > 235
        };
        let rows: Vec<usize> = (184..620)
            .filter(|&y| (20..712).any(|x| coloured(x, y)))
            .collect();
        let mut bands: Vec<(usize, usize)> = Vec::new();
        for row in rows {
            match bands.last_mut() {
                Some(band) if row <= band.1 + 1 => band.1 = row,
                _ => bands.push((row, row)),
            }
        }
        let bars: Vec<(usize, usize)> = bands
            .into_iter()
            .filter(|band| band.1 - band.0 >= 20)
            .map(|band| (band.0, band.1))
            .collect();
        assert_eq!(
            bars.len(),
            3,
            "the Limits tab draws {} full bars, not three",
            bars.len()
        );
        for (band, time_left) in bars.iter().zip([25.0f64, 60.0, 40.0]) {
            let expected = 20 + (672.0 * time_left / 100.0).round() as usize;
            let marker = (expected.saturating_sub(4)..expected + 5).any(|x| {
                ((band.0 + 5)..=(band.1 - 5))
                    .filter(|&y| white(x, y))
                    .count()
                    >= 12
            });
            assert!(
                marker,
                "no white time-left marker near x={expected} in the bar at y={}..{}",
                band.0, band.1
            );
        }
    }

    fn plain_snapshot() -> IslandSnapshot {
        IslandSnapshot {
            collapsed: Collapsed::Idle { today_usd: 0.0 },
            live_tokens_per_second: None,
            combined: None,
            rows: Vec::new(),
            hidden_rows: 0,
            bars: Vec::new(),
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

    fn expanded_island() -> IslandWindow {
        crate::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        let view = bridge::expanded_view(
            &plain_snapshot(),
            clock(),
            ShareRings::Off,
            SharePeriod::Today,
            false,
        );
        bridge::IslandOdometers::default().show_expanded(&island, &view);
        island
    }

    #[test]
    fn the_island_footer_shows_a_blue_details_link() {
        let _island = expanded_island();
        let buffer = crate::test_platform::render_last_window_to_buffer(640, 200);
        let blue = |x: usize, y: usize| {
            let pixel = &buffer[y * 640 + x];
            pixel.b > 150
                && pixel.b.saturating_sub(pixel.r) > 90
                && pixel.b.saturating_sub(pixel.g) > 50
        };
        let count = (40..200)
            .flat_map(|y| (300..520).map(move |x| (x, y)))
            .filter(|(x, y)| blue(*x, *y))
            .count();
        assert!(
            count >= 40,
            "the footer shows no blue 'Details ›' link ({count} blue pixels)"
        );
    }

    #[test]
    fn invoking_the_details_callback_opens_the_usage_window() {
        let island = expanded_island();
        let handle = usage_handle();
        let panel = UsagePanel::new(handle.clone());
        let slot: Rc<RefCell<Option<UsageWindow>>> = Rc::new(RefCell::new(None));
        let open: Rc<dyn Fn()> = {
            let panel = Rc::clone(&panel);
            let slot = Rc::clone(&slot);
            Rc::new(move || panel.open(&slot))
        };
        let open_for_island = Rc::clone(&open);
        island.on_open_details(move || {
            open_for_island();
        });
        island.invoke_open_details();
        assert!(
            slot.borrow().is_some(),
            "the details link does not open the Usage window"
        );
        open();
        assert_eq!(
            slot.borrow().iter().count(),
            1,
            "a second open made a second window"
        );
    }
}
