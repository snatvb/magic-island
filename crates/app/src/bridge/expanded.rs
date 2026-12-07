use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::island::{IslandSnapshot, SessionRow, Share};
use magic_island_core::money::format_usd;
use magic_island_core::session::Provider;
use magic_island_core::settings::{SharePeriod, ShareRings};
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;

use crate::agent_colour;
use crate::{LegendEntry, RowView, ShareSlice};

use super::{PanelLimits, empty_rows_text, panel_limits, usd_text};

#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedView {
    pub rows: Vec<RowView>,
    pub empty_text: String,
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
    pub colour: (u8, u8, u8),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LegendView {
    pub label: String,
    pub amount: String,
    pub percent: String,
    pub colour: (u8, u8, u8),
}

pub(super) const OUTER: f64 = 20.0;
pub(super) const INNER: f64 = 13.0;
pub(crate) const TOTAL_ROOM: f32 = (2.0 * INNER - 4.0) as f32;
pub(super) const OTHER_COLOUR: (u8, u8, u8) = (0x66, 0x66, 0x66);
pub(super) const MODEL_COLOURS: [(u8, u8, u8); 4] = [
    (0xe0, 0x7a, 0x4f),
    (0x60, 0xa5, 0xfa),
    (0x34, 0xd3, 0x99),
    (0xa7, 0x8b, 0xfa),
];

pub fn flipped_rings(rings: ShareRings) -> ShareRings {
    match rings {
        ShareRings::Money => ShareRings::Tokens,
        ShareRings::Tokens => ShareRings::Money,
        ShareRings::Off => ShareRings::Off,
    }
}

fn entry_colour(colour: (u8, u8, u8), label: &str, model: bool) -> (u8, u8, u8) {
    if model {
        return colour;
    }
    Provider::ALL
        .into_iter()
        .find(|provider| provider.name() == label)
        .map_or(colour, agent_colour::rgb)
}

pub(super) fn coordinate(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

pub(super) fn point(radius: f64, degrees: f64) -> (f64, f64) {
    let radians = degrees.to_radians();
    (
        OUTER + radius * radians.sin(),
        OUTER - radius * radians.cos(),
    )
}

pub(super) fn sector_path(start: f64, end: f64) -> String {
    let (x0, y0) = point(OUTER, start);
    let (x1, y1) = point(OUTER, end);
    let (i0x, i0y) = point(INNER, start);
    let (i1x, i1y) = point(INNER, end);
    let large = if end - start > 180.0 { 1 } else { 0 };
    format!(
        "M {} {} A 20 20 0 {large} 1 {} {} L {} {} A 13 13 0 {large} 0 {} {} Z",
        coordinate(x0),
        coordinate(y0),
        coordinate(x1),
        coordinate(y1),
        coordinate(i1x),
        coordinate(i1y),
        coordinate(i0x),
        coordinate(i0y),
    )
}

pub(super) fn full_ring_path() -> String {
    "M 20 0 A 20 20 0 1 1 20 40 A 20 20 0 1 1 20 0 M 20 7 A 13 13 0 1 0 20 33 A 13 13 0 1 0 20 7 Z"
        .to_string()
}

pub(super) const FULL_RING_FROM: f64 = 359.99;

pub(super) fn same_point(from: (f64, f64), to: (f64, f64)) -> bool {
    (coordinate(from.0), coordinate(from.1)) == (coordinate(to.0), coordinate(to.1))
}

pub(super) fn slice_invisible(start: f64, sweep: f64) -> bool {
    same_point(point(OUTER, start), point(OUTER, start + sweep))
        && same_point(point(INNER, start), point(INNER, start + sweep))
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Measure {
    Money,
    Tokens,
}

fn measure_of(rings: ShareRings) -> Measure {
    match rings {
        ShareRings::Off | ShareRings::Money => Measure::Money,
        ShareRings::Tokens => Measure::Tokens,
    }
}

pub(super) struct Displayed {
    label: String,
    value: f64,
    amount: String,
    colour: (u8, u8, u8),
}

pub(super) fn measure_value(share: &Share, measure: Measure) -> f64 {
    match measure {
        Measure::Money => share.usd,
        Measure::Tokens => share.tokens as f64,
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

pub(super) fn ordered_shares(shares: &[Share], measure: Measure) -> Vec<&Share> {
    let mut ordered: Vec<&Share> = shares.iter().collect();
    if measure == Measure::Tokens {
        ordered.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.label.cmp(&b.label)));
    }
    ordered
}

pub(super) fn displayed_entries(
    shares: &[&Share],
    measure: Measure,
    model: bool,
) -> Vec<Displayed> {
    let counted: Vec<&&Share> = shares
        .iter()
        .filter(|share| measure_value(share, measure) > 0.0)
        .collect();
    let named_count = if counted.len() <= 4 { counted.len() } else { 3 };
    let mut entries: Vec<Displayed> = counted[..named_count]
        .iter()
        .enumerate()
        .map(|(index, share)| {
            let value = measure_value(share, measure);
            Displayed {
                label: share.label.clone(),
                value,
                amount: amount_text(value, measure),
                colour: entry_colour(MODEL_COLOURS[index], &share.label, model),
            }
        })
        .collect();
    if counted.len() <= 4 {
        return entries;
    }
    let merged: f64 = counted
        .iter()
        .skip(3)
        .map(|share| measure_value(share, measure))
        .sum();
    entries.push(Displayed {
        label: "Other".to_string(),
        value: merged,
        amount: amount_text(merged, measure),
        colour: OTHER_COLOUR,
    });
    entries
}

pub(super) fn percent_of(value: f64, total: f64) -> String {
    let percent = value / total * 100.0;
    if percent < 1.0 {
        "<1%".to_string()
    } else {
        format!("{}%", percent.round())
    }
}

fn percent_shown(value: f64, total: f64) -> String {
    if value <= 0.0 {
        "0%".to_string()
    } else {
        percent_of(value, total)
    }
}

pub(super) fn slices_from_sweeps(sweeps: &[f64], colours: &[(u8, u8, u8)]) -> Vec<SliceView> {
    let mut slices = Vec::new();
    let mut start = 0.0;
    for (index, sweep) in sweeps.iter().enumerate() {
        let colour = colours.get(index).copied().unwrap_or(OTHER_COLOUR);
        if *sweep >= FULL_RING_FROM {
            slices.push(SliceView {
                commands: full_ring_path(),
                colour,
            });
        } else if !slice_invisible(start, *sweep) {
            slices.push(SliceView {
                commands: sector_path(start, start + *sweep),
                colour,
            });
        }
        start += sweep;
    }
    slices
}

pub(super) struct RingOutput {
    pub(super) slices: Vec<SliceView>,
    pub(super) legend: Vec<LegendView>,
    pub(super) sweeps: Vec<f64>,
    pub(super) total: String,
    pub(super) visible: bool,
}

fn blank_ring() -> RingOutput {
    RingOutput {
        slices: Vec::new(),
        legend: Vec::new(),
        sweeps: Vec::new(),
        total: String::new(),
        visible: false,
    }
}

fn ring_from(
    entries: &[Displayed],
    shown: Measure,
    keep_zero: bool,
    setting_counted: usize,
) -> RingOutput {
    let total: f64 = entries.iter().map(|entry| entry.value).sum();
    if entries.is_empty() || !(keep_zero || total > 0.0) {
        return blank_ring();
    }
    let sweeps: Vec<f64> = entries
        .iter()
        .map(|entry| {
            if total > 0.0 {
                entry.value / total * 360.0
            } else {
                0.0
            }
        })
        .collect();
    let colours: Vec<(u8, u8, u8)> = entries.iter().map(|entry| entry.colour).collect();
    let legend = entries
        .iter()
        .map(|entry| LegendView {
            label: entry.label.clone(),
            amount: entry.amount.clone(),
            percent: percent_shown(entry.value, total),
            colour: entry.colour,
        })
        .collect();
    let slices = slices_from_sweeps(&sweeps, &colours);
    let visible = if keep_zero {
        setting_counted > 0
    } else {
        !slices.is_empty()
    };
    RingOutput {
        slices,
        legend,
        sweeps,
        total: total_text(total, shown),
        visible,
    }
}

fn displayed(
    label: &str,
    value: f64,
    shown: Measure,
    colour: (u8, u8, u8),
    model: bool,
) -> Displayed {
    Displayed {
        label: label.to_string(),
        value,
        amount: amount_text(value, shown),
        colour: entry_colour(colour, label, model),
    }
}

pub(super) fn ring(shares: &[Share], model: bool, shown: Measure) -> RingOutput {
    let ordered = ordered_shares(shares, shown);
    let entries = displayed_entries(&ordered, shown, model);
    ring_from(&entries, shown, false, 0)
}

pub(super) fn flipped_ring(
    shares: &[Share],
    model: bool,
    shown: Measure,
    setting: Measure,
) -> RingOutput {
    let (entries, counted) = flipped_entries(shares, shown, setting, model);
    ring_from(&entries, shown, true, counted)
}

fn flipped_entries(
    shares: &[Share],
    shown: Measure,
    setting: Measure,
    model: bool,
) -> (Vec<Displayed>, usize) {
    let counted: Vec<&Share> = ordered_shares(shares, setting)
        .into_iter()
        .filter(|share| measure_value(share, setting) > 0.0)
        .collect();
    let named_count = if counted.len() <= 4 { counted.len() } else { 3 };
    let named: Vec<&str> = counted[..named_count]
        .iter()
        .map(|share| share.label.as_str())
        .collect();
    let mut entries: Vec<Displayed> = counted[..named_count]
        .iter()
        .enumerate()
        .map(|(index, share)| {
            displayed(
                &share.label,
                measure_value(share, shown),
                shown,
                MODEL_COLOURS[index],
                model,
            )
        })
        .collect();
    let merged: f64 = shares
        .iter()
        .filter(|share| !named.contains(&share.label.as_str()))
        .map(|share| measure_value(share, shown))
        .sum();
    if named.len() < counted.len() {
        entries.push(displayed("Other", merged, shown, OTHER_COLOUR, model));
    } else if merged > 0.0 {
        if let Some(last) = entries.get_mut(3) {
            last.value += merged;
            last.amount = amount_text(last.value, shown);
            last.label = "Other".to_string();
            last.colour = OTHER_COLOUR;
        } else {
            entries.push(displayed("Other", merged, shown, OTHER_COLOUR, model));
        }
    }
    (entries, counted.len())
}

pub fn format_turn(elapsed: TimeDelta) -> String {
    let seconds = elapsed.num_seconds().max(0);
    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let seconds = seconds % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

pub fn format_reset(left: TimeDelta) -> String {
    if left <= TimeDelta::zero() {
        return "now".to_string();
    }
    let seconds = left.num_seconds();
    if seconds < 3600 {
        let started_minutes = (left.num_milliseconds() + 59_999) / 60_000;
        return format!("{started_minutes}m");
    }
    let hours = seconds / 3600;
    if hours < 24 {
        return format!("{hours}h {}m", (seconds % 3600) / 60);
    }
    format!("{}d {}h", hours / 24, hours % 24)
}

pub(super) const MAX_SUB_ROWS: usize = 3;

pub(super) fn row_view(
    row: &SessionRow,
    sub: bool,
    now: DateTime<Utc>,
    show_speed: bool,
) -> RowView {
    let timer = row
        .running_since
        .map_or_else(String::new, |since| format_turn(now - since));
    RowView {
        id: row.id.as_str().into(),
        name: row.name.as_str().into(),
        model: row.model.as_str().into(),
        cost: format_usd(row.cost_usd).as_str().into(),
        speed: if show_speed {
            row.tokens_per_second
                .map_or_else(String::new, speed_amount)
                .as_str()
                .into()
        } else {
            SharedString::default()
        },
        timer: timer.as_str().into(),
        running: sub || row.running_since.is_some(),
        provider: row.provider.key().into(),
        sub,
        cost_glyphs: ModelRc::default(),
        speed_glyphs: ModelRc::default(),
    }
}

fn other_measure(measure: Measure) -> Measure {
    match measure {
        Measure::Money => Measure::Tokens,
        Measure::Tokens => Measure::Money,
    }
}

fn plain_rows(shares: &[Share], setting: Measure) -> usize {
    shares
        .iter()
        .filter(|share| measure_value(share, setting) > 0.0)
        .count()
        .min(MODEL_COLOURS.len())
}

fn flipped_rows(shares: &[Share], setting: Measure) -> usize {
    let counted = plain_rows(shares, setting);
    if counted == MODEL_COLOURS.len() {
        return counted;
    }
    let shown = other_measure(setting);
    let unnamed: f64 = shares
        .iter()
        .filter(|share| measure_value(share, setting) <= 0.0)
        .map(|share| measure_value(share, shown))
        .sum();
    if unnamed > 0.0 { counted + 1 } else { counted }
}

pub(super) fn legend_rows(models: &[Share], agents: &[Share]) -> i32 {
    [Measure::Money, Measure::Tokens]
        .into_iter()
        .flat_map(|setting| {
            [
                plain_rows(models, setting),
                plain_rows(agents, setting),
                flipped_rows(models, setting),
                flipped_rows(agents, setting),
            ]
        })
        .max()
        .unwrap_or_default() as i32
}

pub fn expanded_view(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    rings: ShareRings,
    period: SharePeriod,
    show_speed: bool,
) -> ExpandedView {
    expanded_view_flipped(snapshot, now, rings, rings, period, show_speed)
}

pub(super) fn expanded_view_flipped(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    shown: ShareRings,
    colour_order: ShareRings,
    period: SharePeriod,
    show_speed: bool,
) -> ExpandedView {
    let mut rows: Vec<RowView> = Vec::new();
    for row in &snapshot.rows {
        rows.push(row_view(row, false, now, show_speed));
        rows.extend(
            row.children
                .iter()
                .take(MAX_SUB_ROWS)
                .map(|child| row_view(child, true, now, show_speed)),
        );
    }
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
    let (model_ring, agent_ring) = if measure == setting {
        (ring(models, true, measure), ring(agents, false, measure))
    } else {
        (
            flipped_ring(models, true, measure, setting),
            flipped_ring(agents, false, measure, setting),
        )
    };
    ExpandedView {
        rows,
        empty_text: empty_rows_text(snapshot.period).to_string(),
        limits: panel_limits(snapshot, now),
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
        colour: slint::Color::from_rgb_u8(slice.colour.0, slice.colour.1, slice.colour.2),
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
        colour: slint::Color::from_rgb_u8(entry.colour.0, entry.colour.1, entry.colour.2),
    }
}

pub(super) fn model_of<T, U: Clone + 'static>(
    items: &[T],
    convert: impl Fn(&T) -> U,
) -> ModelRc<U> {
    ModelRc::from(Rc::new(VecModel::from(
        items.iter().map(convert).collect::<Vec<U>>(),
    )))
}
