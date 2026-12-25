use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_island::usage::UsageReport;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::{AppWindow, UsageEntry, UsageState};
use magic_island_protocol::DataEvent;

use crate::chart::{PlotSize, plot_image};
pub(crate) use crate::chart::{chart_view, hover_index, point_share};

mod format;
use format::{axis_amount, percent, share_value};
pub(crate) use format::{token_count, usd};

mod limit_grid;
mod limit_name;
mod limits;
pub use limits::*;

mod machine_cells;
use machine_cells::machine_cells;

mod machines;
use machines::{Machines, Shown, Watch};
pub use machines::{MachinesLink, deliver_of_machine};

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
use type_tip::{RowTip, row_tip};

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
    shown: Option<UsageReport>,
    limits: LimitStrip,
    machines: Machines,
    harness: Option<Provider>,
}

#[derive(Clone, Copy)]
enum Redraw {
    Afresh,
    InPlace,
}

impl UsageShared {
    fn show_limits(&self, window: &AppWindow) {
        show_limits(window, &self.limits, &self.machines);
    }

    fn show_by_machine(&self, window: &AppWindow) {
        let shares = self.machines.shares(self.report.as_ref());
        let tokens = state(window).get_tab() == 1;
        let cells = machine_cells(shares, tokens, self.machines.is_unfolded());
        state(window).set_machine_rows(model(cells.machines));
        state(window).set_more_machines(cells.rest.unwrap_or_default());
        state(window).set_machines_unfolded(cells.can_be_folded);
    }

    fn show(&mut self, window: &AppWindow, redraw: Redraw) {
        let shown = self.machines.shown(self.report.as_ref());
        self.machines.show_picker(window);
        self.show_by_machine(window);
        state(window).set_loading(matches!(shown, Shown::Loading));
        state(window).set_unanswered(match &shown {
            Shown::NotAnswered(name) => slint::format!("{name} has not answered"),
            Shown::Loading | Shown::Report(_) => SharedString::default(),
        });
        self.shown = match shown {
            Shown::Report(report) => Some(*report),
            Shown::Loading | Shown::NotAnswered(_) => None,
        };
        if let Some(report) = &self.shown {
            breakdown::point_at_harness(window, report, self.harness);
        }
        match (&self.shown, redraw) {
            (Some(report), Redraw::Afresh) => render(window, report),
            (Some(report), Redraw::InPlace) => render_in_place(window, report),
            (None, _) => {
                state(window).set_hovered(false);
                hide_row_tip(window);
            }
        }
    }
}

pub type UsageHandle = Arc<Mutex<UsageShared>>;

pub fn usage_handle() -> UsageHandle {
    Arc::new(Mutex::new(UsageShared::default()))
}

pub struct UsagePanel {
    handle: UsageHandle,
    sender: RefCell<Option<Sender<DataEvent>>>,
    wake: RefCell<Option<Sender<()>>>,
    watch: Watch,
    me: Weak<UsagePanel>,
}

impl UsagePanel {
    pub fn new(handle: UsageHandle) -> Rc<UsagePanel> {
        Rc::new_cyclic(|me| UsagePanel {
            handle,
            sender: RefCell::new(None),
            wake: RefCell::new(None),
            watch: Watch::default(),
            me: me.clone(),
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
        {
            let mut shared = self.handle.lock().unwrap();
            shared.window = Some(window.as_weak());
            shared.show_limits(window);
        }
        self.request(window);
    }

    pub fn attach(self: &Rc<Self>, window: &AppWindow) {
        self.handle.lock().unwrap().harness = None;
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
        let for_machine = Rc::clone(self);
        state(window).on_machine_chosen(move |index| {
            if let Some(window) = for_machine.window() {
                for_machine.choose_machine(&window, index);
            }
        });
        let for_fold = Rc::clone(self);
        state(window).on_machines_fold_clicked(move || {
            if let Some(window) = for_fold.window() {
                let mut shared = for_fold.handle.lock().unwrap();
                shared.machines.toggle_fold();
                shared.show_by_machine(&window);
            }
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
                for_harness.remember_harness(index);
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
        {
            let mut shared = self.handle.lock().unwrap();
            shared.report = None;
            shared.shown = None;
        }
        if let Some(sender) = self.sender.borrow().as_ref() {
            let _ = sender.send(DataEvent::UsageRequested(requested_period(window)));
        }
        self.ask_machines(window);
    }

    fn render_current(&self, window: &AppWindow) {
        let mut shared = self.handle.lock().unwrap();
        if shared.report.is_some() {
            shared.show(window, Redraw::Afresh);
        }
    }

    fn remember_harness(&self, index: i32) {
        let mut shared = self.handle.lock().unwrap();
        shared.harness = shared
            .shown
            .as_ref()
            .and_then(|report| breakdown::harness_at(report, index));
    }

    fn refresh_breakdown(&self, window: &AppWindow) {
        if let Some(report) = &self.handle.lock().unwrap().shown {
            breakdown::show(window, report);
        }
    }

    fn hover(&self, window: &AppWindow, share: f64) {
        let shared = self.handle.lock().unwrap();
        if let Some(report) = shared.shown.as_ref() {
            hover_chart(window, report, share);
        }
    }

    fn fill_row_tip(&self, window: &AppWindow, index: i32) -> bool {
        let shared = self.handle.lock().unwrap();
        let tip = shared
            .shown
            .as_ref()
            .and_then(|report| tip_of_row(window, report, index));
        let found = tip.is_some();
        if let Some(tip) = tip {
            show_row_tip(window, tip);
        }
        found
    }
}

fn requested_period(window: &AppWindow) -> UsagePeriod {
    PERIODS[state(window).get_requested_period().clamp(0, 2) as usize]
}

fn hover_chart(window: &AppWindow, report: &UsageReport, share: f64) {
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

fn tip_of_row(window: &AppWindow, report: &UsageReport, index: i32) -> Option<RowTip> {
    let row = breakdown::shown_row(window, report, usize::try_from(index).ok()?)?;
    row_tip(&row, state(window).get_tab() == 1, &palette(window))
}

fn show_row_tip(window: &AppWindow, tip: RowTip) {
    state(window).set_row_tip_label(tip.label);
    state(window).set_row_tip_amount(tip.amount);
    state(window).set_row_tip_types(model(tip.types));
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
    shared.report = Some(report);
    state(&window).set_hovered(false);
    shared.show(&window, Redraw::Afresh);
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
    render_figures(window, report);
    breakdown::show(window, report);
}

fn render_in_place(window: &AppWindow, report: &UsageReport) {
    let tip_row = window.get_row_tip_row();
    render_figures(window, report);
    breakdown::update(window, report);
    if state(window).get_hovered() {
        hover_chart(window, report, f64::from(state(window).get_marker_share()));
    }
    let same_row = tip_of_row(window, report, tip_row)
        .filter(|tip| tip.label == state(window).get_row_tip_label());
    match same_row {
        Some(tip) => show_row_tip(window, tip),
        None if tip_row >= 0 => hide_row_tip(window),
        None => {}
    }
}

fn render_figures(window: &AppWindow, report: &UsageReport) {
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

#[cfg(test)]
mod tests;

#[cfg(test)]
mod breakdown_tests;
