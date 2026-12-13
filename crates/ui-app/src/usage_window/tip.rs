use magic_island_domain::session::Provider;
use magic_island_island::usage::UsageReport;
use slint::SharedString;

use super::{provider_value, stamp, token_count, usd};
use crate::ChartTipRow;

#[derive(Default)]
pub(crate) struct ChartTip {
    pub(crate) title: String,
    pub(crate) rows: Vec<ChartTipRow>,
    pub(crate) total: String,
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
                colour: magic_island_ui_kit::agent_colour::of(*provider),
            })
            .collect(),
        total: shown(total),
    })
}

fn amount(value: f64, tokens: bool) -> String {
    if tokens {
        token_count(value.max(0.0).round() as u64)
    } else {
        usd(value)
    }
}
