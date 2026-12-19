use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use magic_island_domain::period::UsagePeriod;
use magic_island_island::usage::UsageReport;
use magic_island_pricing::money::round_to_cents;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, UsageEntry, UsageState};
use magic_island_protocol::DataEvent;

use crate::chart::{PlotSize, plot_image};
pub(crate) use crate::chart::{chart_view, hover_index, point_share};

mod limit_name;
mod limits;
pub use limits::*;

mod palette;
use palette::palette;

mod progress;

mod breakdown;

mod rows;
mod series;
use rows::{agent_rows, totals_rows, type_rows};
use series::x_labels;
pub(crate) use series::{chart_axis, chart_layers, chart_ticks, provider_value, stamp};

mod tip;
pub(crate) use tip::chart_tip;

mod type_tip;
use type_tip::row_tip;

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
        let for_search = Rc::clone(self);
        state(window).on_breakdown_search_changed(move || {
            if let Some(window) = for_search.window() {
                for_search.refresh_breakdown(&window);
            }
        });
        let for_harness = Rc::clone(self);
        state(window).on_breakdown_harness_chosen(move |index| {
            if let Some(window) = for_harness.window() {
                state(&window).set_breakdown_harness_index(index);
                for_harness.refresh_breakdown(&window);
            }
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
        let for_row_tip = Rc::clone(self);
        state(window).on_row_tip_for(move |index| {
            for_row_tip
                .window()
                .is_some_and(|window| for_row_tip.fill_row_tip(&window, index))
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
        hide_row_tip(window);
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

    fn refresh_breakdown(&self, window: &AppWindow) {
        let report = self.handle.lock().unwrap().report.clone();
        if let Some(report) = report {
            breakdown::show(window, &report);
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

    fn fill_row_tip(&self, window: &AppWindow, index: i32) -> bool {
        let shared = self.handle.lock().unwrap();
        let Some(report) = shared.report.as_ref() else {
            return false;
        };
        let Ok(index) = usize::try_from(index) else {
            return false;
        };
        let tokens = state(window).get_tab() == 1;
        let Some(tip) = breakdown::shown_row(window, report, index)
            .and_then(|row| row_tip(&row, tokens, &palette(window)))
        else {
            return false;
        };
        state(window).set_row_tip_label(tip.label);
        state(window).set_row_tip_amount(tip.amount);
        state(window).set_row_tip_types(model(tip.types));
        true
    }
}

fn hide_row_tip(window: &AppWindow) {
    let generation = state(window).get_row_tip_generation();
    state(window).set_row_tip_generation(generation.wrapping_add(1));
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
    breakdown::show(window, report);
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

#[cfg(test)]
mod tests;

#[cfg(test)]
mod breakdown_tests;
