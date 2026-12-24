use chrono::{DateTime, Utc};
use magic_island_island::IslandSnapshot;
use magic_island_pricing::money::format_usd;
#[cfg(any(test, feature = "test-platform"))]
use magic_island_settings::{CountedMachines, HiddenLimits};
use magic_island_settings::{SharePeriod, ShareRings};
use magic_island_ui_kit::agent_colour::{self, Rgb};

use crate::{LegendEntry, MachineMark, RowView, ShareSlice};

use super::fold::working_agents;
use super::{
    LimitOptions, PanelLimits, RowOptions, empty_rows_text, machine_marks, panel_rows,
    shown_panel_limits, usd_text,
};

mod ring;
pub(super) use ring::slices_from_sweeps;
use ring::{INNER, Measure, legend_rows, measure_of, ring};

#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedView {
    pub rows: Vec<RowView>,
    pub speed_column: bool,
    pub share_column: bool,
    pub empty_text: String,
    pub machines: Vec<MachineMark>,
    pub limits: PanelLimits,
    pub today: String,
    pub week: String,
    pub month: String,
    pub shares_visible: bool,
    pub model_slices: Vec<SliceView>,
    pub model_legend: Vec<LegendView>,
    pub agent_slices: Vec<SliceView>,
    pub agent_legend: Vec<LegendView>,
    pub model_total: String,
    pub agent_total: String,
    pub model_sweeps: Vec<f64>,
    pub agent_sweeps: Vec<f64>,
    pub share_legend_rows: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SliceView {
    pub commands: String,
    pub colour: Rgb,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegendView {
    pub label: String,
    pub amount: String,
    pub percent: String,
    pub colour: Rgb,
}

pub(crate) const TOTAL_ROOM: f32 = (2.0 * INNER - 4.0) as f32;
pub(super) const OTHER_COLOUR: Rgb = (0x66, 0x66, 0x66);

pub fn flipped_rings(rings: ShareRings) -> ShareRings {
    match rings {
        ShareRings::Money => ShareRings::Tokens,
        ShareRings::Tokens => ShareRings::Money,
        ShareRings::Off => ShareRings::Off,
    }
}

pub(crate) fn speed_amount(speed: f64) -> String {
    if speed < 1_000.0 && speed.round() < 1_000.0 {
        return format!("{} t/s", speed.round());
    }
    let scaled = speed / 1_000.0;
    let tenths = (scaled * 10.0).round();
    if tenths >= 100.0 {
        format!("{:.0}k t/s", scaled.round())
    } else {
        format!("{:.1}k t/s", tenths / 10.0)
    }
}

pub(crate) fn token_amount(tokens: u64) -> String {
    if tokens < 1_000 {
        return format!("{tokens}");
    }
    let (scaled, suffix) = if tokens < 999_500 {
        (tokens as f64 / 1_000.0, 'k')
    } else if tokens < 999_500_000 {
        (tokens as f64 / 1_000_000.0, 'M')
    } else {
        (tokens as f64 / 1_000_000_000.0, 'B')
    };
    let tenths = (scaled * 10.0).round();
    if tenths >= 100.0 {
        format!("{:.0}{suffix}", scaled.round())
    } else {
        format!("{:.1}{suffix}", tenths / 10.0)
    }
}

pub(super) fn compact_money(usd: f64) -> String {
    if usd <= 0.0 {
        return "$0".to_string();
    }
    let tenths = (usd * 10.0).round();
    if tenths < 100.0 {
        if tenths < 1.0 {
            return "<$0.1".to_string();
        }
        return format!("${:.1}", tenths / 10.0);
    }
    if usd < 999.5 {
        return format!("${:.0}", usd.round());
    }
    let (scaled, suffix) = if usd < 999_500.0 {
        (usd / 1_000.0, 'k')
    } else if usd < 999_500_000.0 {
        (usd / 1_000_000.0, 'M')
    } else {
        (usd / 1_000_000_000.0, 'B')
    };
    let tenths = (scaled * 10.0).round();
    if tenths >= 100.0 {
        format!("${:.0}{suffix}", scaled.round())
    } else {
        format!("${:.1}{suffix}", tenths / 10.0)
    }
}

pub(super) fn total_text(total: f64, measure: Measure) -> String {
    match measure {
        Measure::Money => compact_money(total),
        Measure::Tokens => token_amount(total as u64),
    }
}

pub(super) fn amount_text(share_value: f64, measure: Measure) -> String {
    match measure {
        Measure::Money => compact_money(share_value),
        Measure::Tokens => token_amount(share_value as u64),
    }
}

#[cfg(any(test, feature = "test-platform"))]
pub fn expanded_view(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    rings: ShareRings,
    period: SharePeriod,
    show_speed: bool,
) -> ExpandedView {
    let rows = RowOptions {
        show_speed,
        ..RowOptions::default()
    };
    expanded_view_flipped(snapshot, now, rings, rings, period, rows)
}

#[cfg(any(test, feature = "test-platform"))]
pub(super) fn expanded_view_flipped(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    shown: ShareRings,
    colour_order: ShareRings,
    period: SharePeriod,
    row_options: RowOptions<'_>,
) -> ExpandedView {
    let everything = LimitOptions {
        hidden: &HiddenLimits::default(),
        machines: CountedMachines::All,
    };
    expanded_view_hiding(
        snapshot,
        now,
        shown,
        colour_order,
        period,
        row_options,
        everything,
    )
}

pub(super) fn expanded_view_hiding(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    shown: ShareRings,
    colour_order: ShareRings,
    period: SharePeriod,
    row_options: RowOptions<'_>,
    limits: LimitOptions<'_>,
) -> ExpandedView {
    let (models, agents) = if shown == ShareRings::Off {
        (&Vec::new(), &Vec::new())
    } else {
        match period {
            SharePeriod::Today => (&snapshot.today_models, &snapshot.today_agents),
            SharePeriod::Week => (&snapshot.week_models, &snapshot.week_agents),
            SharePeriod::Month if snapshot.month_usd.is_some() => {
                (&snapshot.month_models, &snapshot.month_agents)
            }
            SharePeriod::Month => (&Vec::new(), &Vec::new()),
        }
    };
    let measure = measure_of(shown);
    let setting = measure_of(colour_order);
    let shown_rows = || {
        let rows = snapshot.rows.iter();
        rows.flat_map(|row| std::iter::once(row).chain(working_agents(row)))
    };
    let model_ring = ring(models, measure, setting);
    let agent_ring = ring(agents, measure, setting);
    ExpandedView {
        rows: panel_rows(snapshot, now, row_options),
        speed_column: row_options.show_speed
            && shown_rows().any(|row| row.tokens_per_second.is_some()),
        share_column: shown_rows().any(|row| row_options.shows_share_of(row)),
        empty_text: empty_rows_text(snapshot.period).to_string(),
        machines: machine_marks(snapshot, now, row_options.look),
        limits: shown_panel_limits(snapshot, now, limits),
        today: format_usd(snapshot.today_usd),
        week: format_usd(snapshot.week_usd),
        month: usd_text(snapshot.month_usd),
        shares_visible: model_ring.visible || agent_ring.visible,
        model_slices: model_ring.slices,
        model_legend: model_ring.legend,
        agent_slices: agent_ring.slices,
        agent_legend: agent_ring.legend,
        model_total: model_ring.total,
        agent_total: agent_ring.total,
        model_sweeps: model_ring.sweeps,
        agent_sweeps: agent_ring.sweeps,
        share_legend_rows: legend_rows(models, agents),
    }
}

pub(super) fn slint_slice(slice: &SliceView) -> ShareSlice {
    ShareSlice {
        commands: slice.commands.as_str().into(),
        colour: agent_colour::colour(slice.colour),
    }
}

pub(super) fn slint_legend(
    entry: &LegendView,
    previous_amount: &str,
    previous_percent: &str,
) -> LegendEntry {
    LegendEntry {
        label: entry.label.as_str().into(),
        amount: entry.amount.as_str().into(),
        percent: entry.percent.as_str().into(),
        previous_amount: previous_amount.into(),
        previous_percent: previous_percent.into(),
        colour: agent_colour::colour(entry.colour),
    }
}
