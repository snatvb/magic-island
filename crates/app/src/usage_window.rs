use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, NaiveDateTime, Utc};
use magic_island_core::island::LimitBar;
use magic_island_core::limits::LimitKind;
use magic_island_core::money::round_to_cents;
use magic_island_core::session::Provider;
use magic_island_core::usage::{ProviderUsage, UsagePeriod, UsagePoint, UsageReport};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::NORMAL_WINDOW;
use crate::bridge::{LOW_LEFT, bar_kind, format_reset, provider_key, shown_left};
use crate::data::DataEvent;
use crate::placement::{paint_title_bar_once_created, show_in_front};
use crate::{
    ChartGeometry, ChartLayer, ChartTick, ChartTipRow, Theme, UsageAgent, UsageEntry, UsageLimit,
    UsageType, UsageWindow,
};

pub const PERIODS: [UsagePeriod; 3] = [
    UsagePeriod::Hours24,
    UsagePeriod::Days7,
    UsagePeriod::Days30,
];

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
            crate::tray::request_refresh(wake);
        }
        if let Some(sender) = self.sender.borrow().as_ref() {
            let _ = sender.send(DataEvent::OpenCodeChanged);
        }
        if let Some(window) = self.window().filter(|window| window.window().is_visible()) {
            self.request(&window);
        }
    }

    pub fn open(self: &Rc<Self>, slot: &RefCell<Option<UsageWindow>>) {
        if slot.borrow().is_none() {
            NORMAL_WINDOW.store(true, Ordering::Relaxed);
            let created = new_usage_window();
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
            show_in_front(window.window());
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
        let for_hover_end = Rc::clone(self);
        window.on_hover_ended(move || {
            if let Some(window) = for_hover_end.window() {
                window.set_hovered(false);
            }
        });
        let for_refresh = Rc::clone(self);
        window.on_refresh(move || {
            for_refresh.refresh();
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
        window.set_scroll_y(0.0);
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
        let tip = chart_tip(report, index, window.get_tab() == 1);
        window.set_hovered(tip.is_some());
        window.set_marker_share(point_share(index.max(0) as usize, count));
        let tip = tip.unwrap_or_default();
        window.set_tip_title(SharedString::from(tip.title.as_str()));
        window.set_tip_rows(model(tip.rows));
        window.set_tip_total(SharedString::from(tip.total.as_str()));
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
                resets: SharedString::from(resets.as_str()),
                left_line: SharedString::from(format!("{left} % left · {refill}").as_str()),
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
    render(&window, &report);
}

pub(crate) fn new_usage_window() -> Result<UsageWindow, slint::PlatformError> {
    let window = UsageWindow::new()?;
    let view = chart_view(&window);
    window.on_draw_plot(move |width, height, line, layers| {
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

fn render(window: &UsageWindow, report: &UsageReport) {
    let tokens = window.get_tab() == 1;
    let prefix = if report.complete { "" } else { "≥" };
    let amount = if tokens {
        token_count(report.processed_tokens)
    } else {
        usd(report.usd)
    };
    let total = format!("{prefix}{amount}");
    window.set_total(SharedString::from(total.as_str()));
    window.set_note(SharedString::from(usage_note(report)));
    window.set_recounting(report.recounting);
    window.set_period_caption(SharedString::from(period_caption(report.period)));
    window.set_chart_title(SharedString::from(chart_title(report.period, tokens)));
    let (amount_header, last_header) = if tokens {
        ("Tokens", "Cost")
    } else {
        ("Cost", "Tokens")
    };
    window.set_amount_header(SharedString::from(amount_header));
    window.set_last_header(SharedString::from(last_header));
    window.set_types_title(SharedString::from(if tokens {
        "Tokens by type"
    } else {
        "Cost by type"
    }));
    let colours = palette(window);
    window.set_agents(model(agent_rows(report, tokens, &colours)));
    let view = chart_view(window);
    window.set_layers(model(chart_layers(report, tokens, &colours, view)));
    window.set_ticks(model(chart_ticks(&chart_axis(report, tokens), tokens)));
    let labels = x_labels(report);
    window.set_x_left(SharedString::from(labels.0.as_str()));
    window.set_x_middle(SharedString::from(labels.1.as_str()));
    window.set_x_middle_share(point_share(report.points.len() / 2, report.points.len()));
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

fn usage_note(report: &UsageReport) -> &'static str {
    if report.recounting {
        "Recounting older days…"
    } else if !report.complete && report.period != UsagePeriod::Hours24 {
        "Some days are not stored yet, so this is a lower bound."
    } else {
        ""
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
    [Provider::Claude, Provider::OpenCode]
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChartAxis {
    top: f64,
    step: f64,
}

pub(crate) fn chart_axis(report: &UsageReport, tokens: bool) -> ChartAxis {
    let peak = report
        .points
        .iter()
        .filter_map(|point| point.providers.as_ref())
        .flatten()
        .map(|usage| value(usage, tokens))
        .fold(0.0f64, f64::max);
    if peak <= 0.0 {
        return ChartAxis {
            top: 1.0,
            step: 1.0,
        };
    }
    let step = nice_step(peak / 3.0);
    let intervals = (peak / step - 1e-9).ceil().max(1.0);
    ChartAxis {
        top: step * intervals,
        step,
    }
}

fn nice_step(raw: f64) -> f64 {
    let scale = 10f64.powf(raw.log10().floor());
    let mantissa = raw / scale;
    let nice = [1.0, 2.0, 2.5, 5.0]
        .into_iter()
        .find(|nice| mantissa <= nice + 1e-9)
        .unwrap_or(10.0);
    nice * scale
}

fn chart_ticks(axis: &ChartAxis, tokens: bool) -> Vec<ChartTick> {
    let intervals = (axis.top / axis.step).round() as usize;
    (0..=intervals)
        .map(|index| {
            let level = index as f64 * axis.step;
            ChartTick {
                label: SharedString::from(axis_amount(level, tokens).as_str()),
                share: (level / axis.top) as f32,
            }
        })
        .collect()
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ChartView {
    width: f64,
    height: f64,
}

fn chart_view(window: &UsageWindow) -> ChartView {
    let geometry = window.global::<ChartGeometry>();
    ChartView {
        width: f64::from(geometry.get_view_width()),
        height: f64::from(geometry.get_view_height()),
    }
}

fn point_x(index: usize, count: usize, view: ChartView) -> f64 {
    if count < 2 {
        return 0.0;
    }
    index as f64 * view.width / (count - 1) as f64
}

fn level_y(value: f64, axis: &ChartAxis, view: ChartView) -> f64 {
    view.height - value / axis.top * view.height
}

pub(crate) fn chart_layers(
    report: &UsageReport,
    tokens: bool,
    palette: &Palette,
    view: ChartView,
) -> Vec<ChartLayer> {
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
                colour: provider_colour(palette, provider),
            }
        })
        .collect()
}

struct Outline {
    commands: String,
    left: f64,
    right: f64,
}

const LONE_POINT_HALF_WIDTH: f64 = 8.0;

fn outline(run: &[(f64, f64)], view: ChartView) -> Outline {
    let (x, y) = run[0];
    if run.len() == 1 {
        let centre = x.clamp(LONE_POINT_HALF_WIDTH, view.width - LONE_POINT_HALF_WIDTH);
        let left = centre - LONE_POINT_HALF_WIDTH;
        let right = centre + LONE_POINT_HALF_WIDTH;
        return Outline {
            commands: format!("M{left:.1},{y:.1} L{right:.1},{y:.1}"),
            left,
            right,
        };
    }
    let tangents = monotone_tangents(run);
    let mut commands = format!("M{x:.1},{y:.1}");
    for index in 0..run.len() - 1 {
        let (x0, y0) = run[index];
        let (x1, y1) = run[index + 1];
        let third = (x1 - x0) / 3.0;
        commands.push_str(&format!(
            " C{:.1},{:.1} {:.1},{:.1} {x1:.1},{y1:.1}",
            x0 + third,
            y0 + tangents[index] * third,
            x1 - third,
            y1 - tangents[index + 1] * third
        ));
    }
    Outline {
        commands,
        left: x,
        right: run[run.len() - 1].0,
    }
}

fn monotone_tangents(run: &[(f64, f64)]) -> Vec<f64> {
    let last = run.len() - 1;
    let secant =
        |index: usize| (run[index + 1].1 - run[index].1) / (run[index + 1].0 - run[index].0);
    let mut tangents = vec![0.0; run.len()];
    if last == 1 {
        tangents.fill(secant(0));
        return tangents;
    }
    for index in 1..last {
        let before = secant(index - 1);
        let after = secant(index);
        if before * after <= 0.0 {
            continue;
        }
        let width_before = run[index].0 - run[index - 1].0;
        let width_after = run[index + 1].0 - run[index].0;
        let blended = (before * width_after + after * width_before) / (width_before + width_after);
        tangents[index] =
            2.0 * before.signum() * before.abs().min(after.abs()).min(0.5 * blended.abs());
    }
    tangents[0] = (3.0 * secant(0) - tangents[1]) / 2.0;
    tangents[last] = (3.0 * secant(last - 1) - tangents[last - 1]) / 2.0;
    tangents
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PlotSize {
    width: f64,
    height: f64,
    line: f64,
}

const AREA_OPACITY: f64 = 0.22;

fn plot_image(size: PlotSize, view: ChartView, layers: &[ChartLayer]) -> slint::Image {
    if size.width < 1.0 || size.height < 1.0 {
        return slint::Image::default();
    }
    slint::Image::load_from_svg_data(plot_svg(size, view, layers).as_bytes())
        .ok()
        .and_then(|image| image.to_rgba8_premultiplied())
        .map(slint::Image::from_rgba8_premultiplied)
        .unwrap_or_default()
}

fn plot_svg(size: PlotSize, view: ChartView, layers: &[ChartLayer]) -> String {
    let place = |x: f64, y: f64| {
        (
            size.line / 2.0 + x / view.width * (size.width - size.line),
            size.line / 2.0 + y / view.height * (size.height - size.line),
        )
    };
    let areas = layers.iter().map(|layer| {
        format!(
            r#"<path d="{}" fill="{}" fill-opacity="{AREA_OPACITY}"/>"#,
            placed_commands(&layer.fill_commands, place),
            hex(layer.colour)
        )
    });
    let lines = layers.iter().map(|layer| {
        format!(
            r#"<path d="{}" fill="none" stroke="{}" stroke-width="{}"/>"#,
            placed_commands(&layer.stroke_commands, place),
            hex(layer.colour),
            size.line
        )
    });
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{0}" height="{1}" viewBox="0 0 {0} {1}">{2}</svg>"#,
        size.width,
        size.height,
        areas.chain(lines).collect::<String>()
    )
}

fn placed_commands(commands: &str, place: impl Fn(f64, f64) -> (f64, f64)) -> String {
    commands
        .split_whitespace()
        .map(|token| {
            let verb_end = token
                .find(|character: char| !character.is_ascii_alphabetic())
                .unwrap_or(token.len());
            let (verb, point) = token.split_at(verb_end);
            let parsed = point
                .split_once(',')
                .and_then(|(x, y)| Some((x.parse::<f64>().ok()?, y.parse::<f64>().ok()?)));
            match parsed {
                Some((x, y)) => {
                    let (x, y) = place(x, y);
                    format!("{verb}{x:.2},{y:.2}")
                }
                None => token.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn hex(colour: slint::Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}",
        colour.red(),
        colour.green(),
        colour.blue()
    )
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
                provider: SharedString::from(provider_key(*provider)),
                name: SharedString::from(provider_name(*provider)),
                amount: SharedString::from(shown(*value).as_str()),
            })
            .collect(),
        total: shown(total),
    })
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

const SMALLEST_SHOWN_PERCENT: f64 = 0.05;

fn percent(value: f64) -> String {
    if value > 0.0 && value < SMALLEST_SHOWN_PERCENT {
        return "<0.1 %".to_string();
    }
    format!("{value:.1} %")
}

fn agent_rows(report: &UsageReport, tokens: bool, palette: &Palette) -> Vec<UsageAgent> {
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

fn usd(dollars: f64) -> String {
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
