use chrono::NaiveDateTime;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::Provider;
use magic_island_island::usage::{ProviderUsage, UsagePoint, UsageReport};
use slint::SharedString;

use crate::chart::{
    ChartAxis, ChartView, chart_axis as axis_from_peak, chart_ticks as ticks_with, curve::outline,
    level_y, point_x,
};
use crate::{ChartLayer, ChartTick};

use super::axis_amount;

fn value(usage: &ProviderUsage, tokens: bool) -> f64 {
    if tokens {
        usage.processed_tokens as f64
    } else {
        usage.usd
    }
}

pub(crate) fn provider_value(point: &UsagePoint, provider: Provider, tokens: bool) -> Option<f64> {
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

pub(crate) fn stamp(start: NaiveDateTime, period: UsagePeriod) -> String {
    match period {
        UsagePeriod::Hours24 => start.format("%b %-d %H:%M").to_string(),
        _ => start.format("%b %-d").to_string(),
    }
}

pub(super) fn x_labels(report: &UsageReport) -> (String, String, String) {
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
