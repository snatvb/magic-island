use std::collections::BTreeSet;

use magic_island_island::compare::{CompareModel, CompareReport};
use magic_island_pricing::provider_group;
use slint::{ComponentHandle, SharedString};

use super::model;
use super::state;
use crate::chart::{
    ChartView, chart_axis, chart_ticks, chart_view, curve::outline, level_y, point_x,
};
use crate::usage_window::{stamp, usd};
use crate::{
    AppWindow, ChartLayer, ChartTipRow, CompareBar, CompareEditRow, CompareLine, CompareLineRow,
    Theme,
};

const NOTE: &str = "Estimate: another model would spend a different number of tokens.";
const NO_ROWS: &str = "No usage in this period.";
const NO_MODELS: &str = "Pick models to compare with Edit….";
const NO_PRICE: &str = "no price";
const ACTUAL: &str = "Actual";
const CUMULATIVE: &str = "Cumulative";

pub(super) fn render(window: &AppWindow, report: &CompareReport) {
    state(window).set_note(SharedString::from(NOTE));
    let colours = colours(window, report);
    state(window).set_bars(model(bars(report, &colours)));
    state(window).set_layers(model(chart_layers(report, chart_view(window), &colours)));
    state(window).set_ticks(model(chart_ticks(&chart_axis(chart_peak(report)), usd)));
    state(window).set_chart_title(SharedString::from(CUMULATIVE));
    let labels = x_labels(report);
    state(window).set_x_left(SharedString::from(labels.0.as_str()));
    state(window).set_x_middle(SharedString::from(labels.1.as_str()));
    state(window).set_x_middle_share(crate::chart::point_share(
        report.cumulative.len() / 2,
        report.cumulative.len(),
    ));
    state(window).set_x_right(SharedString::from(labels.2.as_str()));
    state(window).set_legend_rows(model(legend_rows(report, &colours)));
    state(window).set_model_options(model(model_options(report)));
    state(window).set_empty(SharedString::from(empty(report)));
}

pub(super) fn colours(window: &AppWindow, report: &CompareReport) -> Colours {
    let theme = window.global::<Theme>();
    let base = [
        theme.get_blue(),
        theme.get_green(),
        theme.get_purple(),
        theme.get_orange(),
        theme.get_yellow(),
        theme.get_speed(),
    ];
    Colours {
        actual: theme.get_secondary(),
        models: report
            .models
            .iter()
            .enumerate()
            .map(|(index, _)| base[index % base.len()])
            .collect(),
    }
}

pub(super) struct Colours {
    actual: slint::Color,
    models: Vec<slint::Color>,
}

const LINE_BASE_WIDTH: f64 = 18.0;
const LINE_CHAR_WIDTH: f64 = 6.2;
const LINE_ROW_CAPACITY: f64 = 760.0;

fn line_width(line: &CompareLine) -> f64 {
    LINE_BASE_WIDTH + LINE_CHAR_WIDTH * line.name.len() as f64
}

fn legend_rows(report: &CompareReport, colours: &Colours) -> Vec<CompareLineRow> {
    chunk_by_width(&lines(report, colours), line_width, LINE_ROW_CAPACITY)
        .into_iter()
        .map(|lines| CompareLineRow {
            lines: model(lines),
        })
        .collect()
}

fn chunk_by_width<T, F>(items: &[T], width: F, capacity: f64) -> Vec<Vec<T>>
where
    T: Clone,
    F: Fn(&T) -> f64,
{
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut used = 0.0;
    for item in items.iter().cloned() {
        let item_width = width(&item);
        if !row.is_empty() && used + item_width > capacity {
            rows.push(std::mem::take(&mut row));
            used = 0.0;
        }
        row.push(item);
        used += item_width;
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

fn bars(report: &CompareReport, colours: &Colours) -> Vec<CompareBar> {
    let prefix = if report.complete { "" } else { "≥" };
    let scale = bar_scale(report);
    let share = |value: f64| if scale > 0.0 { value / scale } else { 0.0 };
    let amount = |value: f64| SharedString::from(format!("{prefix}{}", usd(value)).as_str());
    let mut bars = vec![CompareBar {
        label: SharedString::from(ACTUAL),
        amount: report.actual_usd.map_or_else(SharedString::default, amount),
        diff: SharedString::default(),
        share: report.actual_usd.map_or(0.0, share) as f32,
        colour: colours.actual,
        priced: report.actual_usd.is_some(),
    }];
    bars.extend(ordered_models(report).into_iter().map(|index| {
        model_bar(
            &report.models[index],
            colours.models[index],
            &amount,
            &share,
        )
    }));
    bars
}

fn ordered_models(report: &CompareReport) -> Vec<usize> {
    let mut order: Vec<usize> = (0..report.models.len()).collect();
    order.sort_by(|a, b| cheaper_first(&report.models[*a], &report.models[*b]));
    order
}

fn cheaper_first(a: &CompareModel, b: &CompareModel) -> std::cmp::Ordering {
    a.usd
        .unwrap_or(f64::INFINITY)
        .partial_cmp(&b.usd.unwrap_or(f64::INFINITY))
        .unwrap_or(std::cmp::Ordering::Equal)
        .then_with(|| model_label(a).cmp(&model_label(b)))
}

fn model_bar(
    model: &CompareModel,
    colour: slint::Color,
    amount: &dyn Fn(f64) -> SharedString,
    share: &dyn Fn(f64) -> f64,
) -> CompareBar {
    CompareBar {
        label: SharedString::from(model_label(model).as_str()),
        amount: model.usd.map_or_else(SharedString::default, amount),
        diff: SharedString::from(diff_text(model.diff_percent).as_str()),
        share: model.usd.map_or(0.0, share) as f32,
        colour,
        priced: model.usd.is_some(),
    }
}

fn lines(report: &CompareReport, colours: &Colours) -> Vec<CompareLine> {
    let mut lines = vec![CompareLine {
        name: SharedString::from(ACTUAL),
        colour: colours.actual,
    }];
    lines.extend(
        ordered_models(report)
            .into_iter()
            .filter(|index| report.models[*index].usd.is_some())
            .map(|index| CompareLine {
                name: SharedString::from(model_label(&report.models[index]).as_str()),
                colour: colours.models[index],
            }),
    );
    lines
}

fn model_label(model: &CompareModel) -> String {
    let note = if model.variants > 1 {
        format!(" · {} variants merged", model.variants)
    } else {
        String::new()
    };
    format!("as {}{note}", model.model)
}

fn model_options(report: &CompareReport) -> Vec<SharedString> {
    report
        .used
        .iter()
        .map(|(id, _)| SharedString::from(id.as_str()))
        .collect()
}

pub(super) fn models_label(count: usize) -> String {
    match count {
        0 => "no models".to_string(),
        1 => "1 model".to_string(),
        count => format!("{count} models"),
    }
}

fn empty(report: &CompareReport) -> &'static str {
    if report.used.is_empty() {
        NO_ROWS
    } else if report.query.against.is_empty() {
        NO_MODELS
    } else {
        ""
    }
}

fn x_labels(report: &CompareReport) -> (String, String, String) {
    let label = |point: &magic_island_island::compare::ComparePoint| match report.query.period {
        magic_island_domain::period::UsagePeriod::Hours24 => {
            point.start_local.format("%H:00").to_string()
        }
        _ => point.start_local.format("%b %-d").to_string(),
    };
    let points = &report.cumulative;
    (
        points.first().map(label).unwrap_or_default(),
        points.get(points.len() / 2).map(label).unwrap_or_default(),
        points.last().map(label).unwrap_or_default(),
    )
}

pub(super) fn tip(
    report: &CompareReport,
    index: i32,
    colours: &Colours,
) -> Option<(String, Vec<ChartTipRow>)> {
    let point = report.cumulative.get(usize::try_from(index).ok()?)?;
    let mut rows = Vec::new();
    match report.actual_usd {
        None => rows.push(tip_row(ACTUAL, NO_PRICE.to_string(), colours.actual)),
        Some(_) => {
            if let Some(actual) = point.actual {
                rows.push(tip_row(ACTUAL, usd(actual), colours.actual));
            }
        }
    }
    for (index, model) in report.models.iter().enumerate() {
        if model.usd.is_none() {
            continue;
        }
        let amount = point
            .models
            .get(index)
            .copied()
            .flatten()
            .map_or_else(|| "—".to_string(), usd);
        rows.push(tip_row(
            &format!("as {}", model.model),
            amount,
            colours.models[index],
        ));
    }
    Some((stamp(point.start_local, report.query.period), rows))
}

fn tip_row(name: &str, amount: String, colour: slint::Color) -> ChartTipRow {
    ChartTipRow {
        provider: SharedString::default(),
        name: SharedString::from(name),
        amount: SharedString::from(amount.as_str()),
        colour,
    }
}

const ALL_GROUP: &str = "All";

pub(super) struct EditQuery<'a> {
    pub(super) prices: &'a magic_island_pricing::PriceTable,
    pub(super) search: &'a str,
    pub(super) group: Option<&'a str>,
    pub(super) against: &'a [String],
    pub(super) saved: &'a [String],
    pub(super) seen: &'a [String],
}

impl<'a> EditQuery<'a> {
    fn offered_ids(&self) -> BTreeSet<String> {
        let mut ids: BTreeSet<String> = self
            .prices
            .offered_models(self.seen.iter().map(String::as_str));
        ids.extend(self.against.iter().cloned());
        ids.extend(self.saved.iter().cloned());
        ids
    }
}

pub(super) fn provider_groups(query: &EditQuery) -> Vec<SharedString> {
    let groups: BTreeSet<String> = query
        .offered_ids()
        .iter()
        .map(|id| provider_group(query.prices, id))
        .collect();
    let mut result = vec![SharedString::from(ALL_GROUP)];
    result.extend(groups.into_iter().map(SharedString::from));
    result
}

pub(super) fn edit_rows(query: &EditQuery) -> Vec<CompareEditRow> {
    let needle = query.search.to_lowercase();
    query
        .offered_ids()
        .into_iter()
        .filter(|id| needle.is_empty() || id.to_lowercase().contains(&needle))
        .filter(|id| {
            query
                .group
                .is_none_or(|group| provider_group(query.prices, id) == group)
        })
        .map(|id| CompareEditRow {
            model: SharedString::from(id.as_str()),
            checked: query.against.contains(&id),
            priced: query.prices.has_price(&id),
        })
        .collect()
}

fn diff_text(percent: Option<i64>) -> String {
    match percent {
        Some(value) if value > 0 => format!("+{value}%"),
        Some(value) if value < 0 => format!("−{}%", value.abs()),
        Some(_) => "0%".to_string(),
        None => String::new(),
    }
}

fn bar_scale(report: &CompareReport) -> f64 {
    report
        .models
        .iter()
        .filter_map(|model| model.usd)
        .fold(report.actual_usd.unwrap_or(0.0), f64::max)
        .max(0.0)
}

fn chart_peak(report: &CompareReport) -> f64 {
    report
        .cumulative
        .iter()
        .flat_map(|point| {
            point
                .actual
                .into_iter()
                .chain(point.models.iter().filter_map(|value| *value))
        })
        .fold(0.0f64, f64::max)
}

fn chart_layers(report: &CompareReport, view: ChartView, colours: &Colours) -> Vec<ChartLayer> {
    let count = report.cumulative.len();
    if count == 0 {
        return Vec::new();
    }
    let axis = chart_axis(chart_peak(report));
    let mut layers = Vec::new();
    if report.actual_usd.is_some() {
        let actual: Vec<Option<(f64, f64)>> = report
            .cumulative
            .iter()
            .enumerate()
            .map(|(index, point)| {
                point
                    .actual
                    .map(|level| (point_x(index, count, view), level_y(level, &axis, view)))
            })
            .collect();
        layers.push(layer(&actual, view, colours.actual));
    }
    for (index, model) in report.models.iter().enumerate() {
        if model.usd.is_none() {
            continue;
        }
        let placed: Vec<Option<(f64, f64)>> = report
            .cumulative
            .iter()
            .enumerate()
            .map(|(point_index, point)| {
                point.models.get(index).copied().flatten().map(|level| {
                    (
                        point_x(point_index, count, view),
                        level_y(level, &axis, view),
                    )
                })
            })
            .collect();
        layers.push(layer(&placed, view, colours.models[index]));
    }
    layers
}

fn layer(placed: &[Option<(f64, f64)>], view: ChartView, colour: slint::Color) -> ChartLayer {
    let mut stroke = Vec::new();
    for run in placed.split(Option::is_none).filter(|run| !run.is_empty()) {
        let run: Vec<(f64, f64)> = run.iter().flatten().copied().collect();
        stroke.push(outline(&run, view).commands);
    }
    ChartLayer {
        fill_commands: SharedString::default(),
        stroke_commands: SharedString::from(stroke.join(" ").as_str()),
        colour,
    }
}
