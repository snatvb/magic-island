use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use chrono::NaiveDateTime;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_island::usage::{ProviderUsage, UsagePoint, UsageReport};
use magic_island_pricing::money::round_to_cents;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{
    AppWindow, ChartLayer, ChartTick, ChartTipRow, UsageAgent, UsageEntry, UsageState, UsageType,
};
use magic_island_protocol::DataEvent;

use crate::chart::{
    ChartAxis, PlotSize, chart_axis as axis_from_peak, chart_ticks as ticks_with, curve::outline,
    plot_image, point_x,
};
pub(crate) use crate::chart::{ChartView, chart_view, hover_index, level_y, point_share};

mod limit_name;
mod limits;
pub use limits::*;

mod palette;
use palette::{Palette, palette};

mod progress;

fn state(window: &AppWindow) -> UsageState<'_> {
    window.global::<UsageState>()
}

pub const PERIODS: [UsagePeriod; 3] = [
    UsagePeriod::Hours24,
    UsagePeriod::Days7,
    UsagePeriod::Days30,
];

#[derive(Default)]
pub struct UsageShared {
    window: Option<slint::Weak<AppWindow>>,
    report: Option<UsageReport>,
    limits: LimitStrip,
}

pub type UsageHandle = Arc<Mutex<UsageShared>>;

pub fn usage_handle() -> UsageHandle {
    Arc::new(Mutex::new(UsageShared::default()))
}

pub struct UsagePanel {
    handle: UsageHandle,
    sender: RefCell<Option<Sender<DataEvent>>>,
    wake: RefCell<Option<Sender<()>>>,
}

impl UsagePanel {
    pub fn new(handle: UsageHandle) -> Rc<UsagePanel> {
        Rc::new(UsagePanel {
            handle,
            sender: RefCell::new(None),
            wake: RefCell::new(None),
        })
    }

    pub fn attach_sender(&self, sender: Sender<DataEvent>) {
        *self.sender.borrow_mut() = Some(sender);
    }

    pub fn attach_wake(&self, wake: Sender<()>) {
        *self.wake.borrow_mut() = Some(wake);
    }

    pub fn refresh(&self) {
        if let Some(wake) = self.wake.borrow().as_ref() {
            magic_island_ui_kit::actions::request_refresh(wake);
        }
        if let Some(sender) = self.sender.borrow().as_ref() {
            let _ = sender.send(DataEvent::Refresh);
        }
        if let Some(window) = self.window().filter(|window| window.window().is_visible()) {
            self.request(&window);
        }
    }

    pub fn open(&self, window: &AppWindow) {
        let limits = {
            let mut shared = self.handle.lock().unwrap();
            shared.window = Some(window.as_weak());
            shared.limits.clone()
        };
        show_limits(window, &limits);
        self.request(window);
    }

    pub fn attach(self: &Rc<Self>, window: &AppWindow) {
        let for_period = Rc::clone(self);
        state(window).on_period_chosen(move |index| {
            let Some(window) = for_period.window() else {
                return;
            };
            state(&window).set_period(index);
            for_period.request(&window);
        });
        let for_tab = Rc::clone(self);
        state(window).on_tab_chosen(move |tab| {
            let Some(window) = for_tab.window() else {
                return;
            };
            state(&window).set_tab(tab);
            for_tab.render_current(&window);
        });
        let for_breakdown = Rc::clone(self);
        state(window).on_breakdown_chosen(move |choice| {
            let Some(window) = for_breakdown.window() else {
                return;
            };
            state(&window).set_breakdown_choice(choice);
            for_breakdown.render_current(&window);
        });
        let for_hover = Rc::clone(self);
        state(window).on_hovered_at(move |x| {
            let Some(window) = for_hover.window() else {
                return;
            };
            for_hover.hover(&window, f64::from(x));
        });
        let for_hover_end = Rc::clone(self);
        state(window).on_hover_ended(move || {
            if let Some(window) = for_hover_end.window() {
                state(&window).set_hovered(false);
            }
        });
        let for_refresh = Rc::clone(self);
        state(window).on_refresh(move || {
            for_refresh.refresh();
        });
    }

    fn window(&self) -> Option<AppWindow> {
        self.handle
            .lock()
            .unwrap()
            .window
            .as_ref()
            .and_then(slint::Weak::upgrade)
    }

    fn request(&self, window: &AppWindow) {
        state(window).set_requested_period(state(window).get_period());
        state(window).set_loading(true);
        state(window).set_hovered(false);
        state(window).set_scroll_y(0.0);
        if let Some(sender) = self.sender.borrow().as_ref() {
            let _ = sender.send(DataEvent::UsageRequested(
                PERIODS[state(window).get_period().clamp(0, 2) as usize],
            ));
        }
    }

    fn render_current(&self, window: &AppWindow) {
        let report = self.handle.lock().unwrap().report.clone();
        if let Some(report) = report {
            render(window, &report);
        }
    }

    fn hover(&self, window: &AppWindow, share: f64) {
        let shared = self.handle.lock().unwrap();
        let Some(report) = shared.report.as_ref() else {
            return;
        };
        let count = report.points.len();
        let index = hover_index(share, count);
        let tip = chart_tip(report, index, state(window).get_tab() == 1);
        state(window).set_hovered(tip.is_some());
        state(window).set_marker_share(point_share(index.max(0) as usize, count));
        let tip = tip.unwrap_or_default();
        state(window).set_tip_title(SharedString::from(tip.title.as_str()));
        state(window).set_tip_rows(model(tip.rows));
        state(window).set_tip_total(SharedString::from(tip.total.as_str()));
    }
}

pub fn deliver(handle: &UsageHandle, report: UsageReport) {
    let mut shared = handle.lock().unwrap();
    let Some(window) = shared.window.as_ref().and_then(slint::Weak::upgrade) else {
        return;
    };
    if period_index(report.period) != state(&window).get_requested_period() {
        return;
    }
    shared.report = Some(report.clone());
    state(&window).set_loading(false);
    state(&window).set_hovered(false);
    render(&window, &report);
}

pub fn new_usage_window() -> Result<AppWindow, slint::PlatformError> {
    let window = AppWindow::new()?;
    let view = chart_view(&window);
    state(&window).on_draw_plot(move |width, height, line, layers| {
        plot_image(
            PlotSize {
                width: f64::from(width).round(),
                height: f64::from(height).round(),
                line: f64::from(line),
            },
            view,
            &layers.iter().collect::<Vec<_>>(),
        )
    });
    Ok(window)
}

fn render(window: &AppWindow, report: &UsageReport) {
    let tokens = state(window).get_tab() == 1;
    let prefix = if report.complete { "" } else { "≥" };
    let amount = if tokens {
        token_count(report.processed_tokens)
    } else {
        usd(report.usd)
    };
    let total = format!("{prefix}{amount}");
    state(window).set_total(SharedString::from(total.as_str()));
    progress::show(window, report);
    state(window).set_period_caption(SharedString::from(period_caption(report.period)));
    state(window).set_chart_title(SharedString::from(chart_title(report.period, tokens)));
    let (amount_header, last_header) = if tokens {
        ("Tokens", "Cost")
    } else {
        ("Cost", "Tokens")
    };
    state(window).set_amount_header(SharedString::from(amount_header));
    state(window).set_last_header(SharedString::from(last_header));
    state(window).set_types_title(SharedString::from(if tokens {
        "Tokens by type"
    } else {
        "Cost by type"
    }));
    let colours = palette(window);
    state(window).set_agents(model(agent_rows(report, tokens)));
    let view = chart_view(window);
    state(window).set_layers(model(chart_layers(report, tokens, view)));
    state(window).set_ticks(model(chart_ticks(&chart_axis(report, tokens), tokens)));
    let labels = x_labels(report);
    state(window).set_x_left(SharedString::from(labels.0.as_str()));
    state(window).set_x_middle(SharedString::from(labels.1.as_str()));
    state(window).set_x_middle_share(point_share(report.points.len() / 2, report.points.len()));
    state(window).set_x_right(SharedString::from(labels.2.as_str()));
    state(window).set_totals(model(totals_rows(report)));
    state(window).set_types(model(type_rows(report, tokens, &colours)));
    state(window).set_breakdown(model(breakdown_rows(
        report,
        state(window).get_breakdown_choice() == 0,
        tokens,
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
        (UsagePeriod::Hours24, true) => "Hourly processed tokens",
        (_, false) => "Daily cost",
        (_, true) => "Daily processed tokens",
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
        usage.processed_tokens as f64
    } else {
        usage.usd
    }
}

fn provider_value(point: &UsagePoint, provider: Provider, tokens: bool) -> Option<f64> {
    let providers = point.providers.as_ref()?;
    Some(
        providers
            .iter()
            .find(|usage| usage.provider == provider)
            .map(|usage| value(usage, tokens))
            .unwrap_or_default(),
    )
}

fn charted_providers(report: &UsageReport) -> Vec<Provider> {
    Provider::ALL
        .into_iter()
        .filter(|provider| {
            report
                .points
                .iter()
                .filter_map(|point| point.providers.as_ref())
                .flatten()
                .any(|usage| usage.provider == *provider)
        })
        .collect()
}

pub(crate) fn chart_axis(report: &UsageReport, tokens: bool) -> ChartAxis {
    let peak = report
        .points
        .iter()
        .filter_map(|point| point.providers.as_ref())
        .flatten()
        .map(|usage| value(usage, tokens))
        .fold(0.0f64, f64::max);
    axis_from_peak(peak)
}

pub(crate) fn chart_ticks(axis: &ChartAxis, tokens: bool) -> Vec<ChartTick> {
    ticks_with(axis, |level| axis_amount(level, tokens))
}

fn amount(value: f64, tokens: bool) -> String {
    if tokens {
        token_count(value.max(0.0).round() as u64)
    } else {
        usd(value)
    }
}

const TOKEN_UNITS: [(u64, char); 3] = [(1_000, 'k'), (1_000_000, 'M'), (1_000_000_000, 'B')];

pub(crate) fn token_count(tokens: u64) -> String {
    if tokens < 1_000 {
        return tokens.to_string();
    }
    let (unit, suffix) = TOKEN_UNITS
        .into_iter()
        .find(|(unit, _)| rounded_division(tokens, *unit) < 1_000)
        .unwrap_or(TOKEN_UNITS[2]);
    let tenths = rounded_division(tokens.saturating_mul(10), unit);
    if tenths >= 1_000 {
        return format!("{}{suffix}", rounded_division(tokens, unit));
    }
    match tenths % 10 {
        0 => format!("{}{suffix}", tenths / 10),
        digit => format!("{}.{digit}{suffix}", tenths / 10),
    }
}

fn rounded_division(value: u64, by: u64) -> u64 {
    value / by + u64::from(value % by >= by - by / 2)
}

fn axis_amount(value: f64, tokens: bool) -> String {
    if tokens {
        token_count(value.max(0.0).round() as u64)
    } else if value == 0.0 {
        "$0".to_string()
    } else if value >= 1.0 && value.fract() == 0.0 {
        format!("${}", thousands(value as u64))
    } else {
        usd(value)
    }
}

pub(crate) fn chart_layers(report: &UsageReport, tokens: bool, view: ChartView) -> Vec<ChartLayer> {
    let count = report.points.len();
    if count == 0 {
        return Vec::new();
    }
    let axis = chart_axis(report, tokens);
    charted_providers(report)
        .into_iter()
        .map(|provider| {
            let placed: Vec<Option<(f64, f64)>> = report
                .points
                .iter()
                .enumerate()
                .map(|(index, point)| {
                    provider_value(point, provider, tokens)
                        .map(|level| (point_x(index, count, view), level_y(level, &axis, view)))
                })
                .collect();
            let mut fill = Vec::new();
            let mut stroke = Vec::new();
            for run in placed.split(Option::is_none).filter(|run| !run.is_empty()) {
                let run: Vec<(f64, f64)> = run.iter().flatten().copied().collect();
                let outline = outline(&run, view);
                fill.push(format!(
                    "{} L{:.1},{:.1} L{:.1},{:.1} Z",
                    outline.commands, outline.right, view.height, outline.left, view.height
                ));
                stroke.push(outline.commands);
            }
            ChartLayer {
                fill_commands: SharedString::from(fill.join(" ").as_str()),
                stroke_commands: SharedString::from(stroke.join(" ").as_str()),
                colour: magic_island_ui_kit::agent_colour::of(provider),
            }
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct ChartTip {
    title: String,
    rows: Vec<ChartTipRow>,
    total: String,
}

const UNKNOWN_AMOUNT: &str = "—";

pub(crate) fn chart_tip(report: &UsageReport, index: i32, tokens: bool) -> Option<ChartTip> {
    let point = report.points.get(usize::try_from(index).ok()?)?;
    let values: Vec<(Provider, Option<f64>)> = report
        .providers
        .iter()
        .map(|share| {
            (
                share.provider,
                provider_value(point, share.provider, tokens),
            )
        })
        .collect();
    let shown = |value: Option<f64>| {
        value.map_or_else(|| UNKNOWN_AMOUNT.to_string(), |value| amount(value, tokens))
    };
    let total = point
        .providers
        .is_some()
        .then(|| values.iter().filter_map(|(_, value)| *value).sum());
    Some(ChartTip {
        title: stamp(point.start_local, report.period),
        rows: values
            .iter()
            .map(|(provider, value)| ChartTipRow {
                provider: SharedString::from(provider.key()),
                name: SharedString::from(provider.name()),
                amount: SharedString::from(shown(*value).as_str()),
            })
            .collect(),
        total: shown(total),
    })
}

pub(crate) fn stamp(start: NaiveDateTime, period: UsagePeriod) -> String {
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

const SMALLEST_SHOWN_PERCENT: f64 = 0.05;

fn percent(value: f64) -> String {
    if value > 0.0 && value < SMALLEST_SHOWN_PERCENT {
        return "<0.1 %".to_string();
    }
    format!("{value:.1} %")
}

fn agent_rows(report: &UsageReport, tokens: bool) -> Vec<UsageAgent> {
    report
        .providers
        .iter()
        .map(|share| {
            let money = usd(share.usd);
            let count = token_count(share.processed_tokens);
            let usage_percent = percent(if tokens {
                share_value(share.processed_tokens, report.processed_tokens)
            } else {
                share.share_percent
            });
            UsageAgent {
                name: SharedString::from(share.provider.name()),
                amount: SharedString::from(if tokens { &count } else { &money }.as_str()),
                secondary: SharedString::from(
                    if tokens {
                        format!("{usage_percent} · {money}")
                    } else {
                        format!("{usage_percent} · {count} tokens")
                    }
                    .as_str(),
                ),
                colour: magic_island_ui_kit::agent_colour::of(share.provider),
            }
        })
        .collect()
}

fn totals_rows(report: &UsageReport) -> Vec<UsageEntry> {
    let totals = report.tokens;
    let processed = totals.input + totals.output + totals.cache_write + totals.cache_read;
    [
        ("Processed tokens", token_count(processed)),
        ("Cached input", token_count(totals.cache_read)),
        ("Uncached input", token_count(totals.input)),
        ("Cache write", token_count(totals.cache_write)),
        ("Output", token_count(totals.output)),
        ("Cache savings", usd(report.cache_savings_usd)),
    ]
    .map(|(label, amount)| {
        entry(
            label,
            &amount,
            "",
            "",
            slint::Color::from_rgb_u8(0, 0, 0),
            false,
        )
    })
    .into_iter()
    .collect()
}

pub(crate) fn usd(dollars: f64) -> String {
    let rounded = round_to_cents(dollars);
    let sign = if rounded.negative { "-" } else { "" };
    format!("{sign}${}.{:02}", thousands(rounded.whole), rounded.cents)
}

fn thousands(whole: u64) -> String {
    let digits = whole.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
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
    let share = |part: f64| if total > 0.0 { part / total } else { 0.0 };
    let mut start = 0.0;
    parts
        .into_iter()
        .enumerate()
        .filter(|(_, (_, part))| *part > 0.0)
        .map(|(index, (label, part))| {
            let begins = start;
            start += share(part);
            (index, label, part, begins)
        })
        .collect::<Vec<_>>()
        .into_iter()
        .map(|(index, label, part, begins)| UsageType {
            label: SharedString::from(label),
            amount: SharedString::from(
                if tokens {
                    token_count(part.round() as u64)
                } else {
                    usd(part)
                }
                .as_str(),
            ),
            start: begins as f32,
            fraction: share(part) as f32,
            colour: palette.types[index],
        })
        .collect()
}

fn breakdown_rows(report: &UsageReport, by_model: bool, tokens: bool) -> Vec<UsageEntry> {
    if by_model {
        return report
            .models
            .iter()
            .map(|share| {
                let money = usd(share.usd);
                let count = token_count(share.processed_tokens);
                let share_text = percent(if tokens {
                    share_value(share.processed_tokens, report.processed_tokens)
                } else {
                    share.share_percent
                });
                entry(
                    &share.label,
                    if tokens { &count } else { &money },
                    &share_text,
                    if tokens { &money } else { &count },
                    magic_island_ui_kit::agent_colour::of(share.provider),
                    true,
                )
            })
            .collect();
    }
    report
        .breakdown
        .iter()
        .map(|day| {
            let money = usd(day.usd);
            let count = token_count(day.processed_tokens);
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
mod tests;
