use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::island::{IslandSnapshot, SessionRow, Share};
use magic_island_core::limits::LimitKind;
use magic_island_core::money::format_usd;
use magic_island_core::session::Provider;
use magic_island_core::settings::{SharePeriod, ShareRings};
use slint::{ModelRc, SharedString, VecModel};
use std::rc::Rc;

use crate::{BarView, LegendEntry, RowView, ShareSlice};

use super::{LOW_LEFT, empty_rows_text, shown_left, usd_text};

#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedView {
    pub rows: Vec<RowView>,
    pub empty_text: String,
    pub bars: Vec<BarView>,
    pub today: String,
    pub week: String,
    pub month: String,
    pub shares_visible: bool,
    pub model_slices: Vec<SliceView>,
    pub model_legend: Vec<LegendView>,
    pub agent_slices: Vec<SliceView>,
    pub agent_legend: Vec<LegendView>,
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
pub(super) const OTHER_COLOUR: (u8, u8, u8) = (0x66, 0x66, 0x66);
pub(super) const MODEL_COLOURS: [(u8, u8, u8); 4] = [
    (0xe0, 0x7a, 0x4f),
    (0x60, 0xa5, 0xfa),
    (0x34, 0xd3, 0x99),
    (0xa7, 0x8b, 0xfa),
];

pub(super) fn agent_colour(provider: Provider) -> (u8, u8, u8) {
    match provider {
        Provider::Claude => (0xe0, 0x7a, 0x4f),
        Provider::OpenCode => (0xdd, 0xdd, 0xdd),
        Provider::Codex => (0x10, 0xa3, 0x7f),
    }
}

fn entry_colour(index: usize, label: &str, model: bool) -> (u8, u8, u8) {
    let model_colour = MODEL_COLOURS[index % MODEL_COLOURS.len()];
    if model {
        return model_colour;
    }
    Provider::ALL
        .into_iter()
        .find(|provider| provider.name() == label)
        .map_or(model_colour, agent_colour)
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

pub(super) fn money_amount(usd: f64) -> String {
    if usd > 0.0 && usd < 0.005 {
        return "<$0.01".to_string();
    }
    let cents = (usd * 100.0).round();
    if cents < 1_000.0 {
        return format!("${:.2}", cents / 100.0);
    }
    format!("${:.0}", cents / 100.0)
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

pub(super) fn amount_text(share_value: f64, measure: Measure) -> String {
    match measure {
        Measure::Money => money_amount(share_value),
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
    let shown = |share: &Share, index: usize| {
        let value = measure_value(share, measure);
        Displayed {
            label: share.label.clone(),
            value,
            amount: amount_text(value, measure),
            colour: entry_colour(index, &share.label, model),
        }
    };
    let counted: Vec<&&Share> = shares
        .iter()
        .filter(|share| measure_value(share, measure) > 0.0)
        .collect();
    if counted.len() <= 4 {
        return counted
            .iter()
            .enumerate()
            .map(|(i, share)| shown(share, i))
            .collect();
    }
    let mut entries: Vec<Displayed> = counted
        .iter()
        .take(3)
        .enumerate()
        .map(|(i, share)| shown(share, i))
        .collect();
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

pub(super) fn ring(
    shares: &[Share],
    model: bool,
    measure: Measure,
) -> (Vec<SliceView>, Vec<LegendView>) {
    let entries = displayed_entries(&ordered_shares(shares, measure), measure, model);
    let total: f64 = entries.iter().map(|entry| entry.value).sum();
    if total <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    let mut slices = Vec::new();
    let mut legend = Vec::new();
    let mut start = 0.0;
    for entry in &entries {
        let sweep = entry.value / total * 360.0;
        if sweep >= FULL_RING_FROM {
            slices.push(SliceView {
                commands: full_ring_path(),
                colour: entry.colour,
            });
        } else if !slice_invisible(start, sweep) {
            slices.push(SliceView {
                commands: sector_path(start, start + sweep),
                colour: entry.colour,
            });
        }
        legend.push(LegendView {
            label: entry.label.clone(),
            amount: entry.amount.clone(),
            percent: percent_of(entry.value, total),
            colour: entry.colour,
        });
        start += sweep;
    }
    (slices, legend)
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

pub fn limit_label(kind: &LimitKind) -> &'static str {
    match kind {
        LimitKind::FiveHour => "5h",
        LimitKind::SevenDay | LimitKind::SevenDayModel(_) => "7d",
        LimitKind::Month => "30d",
    }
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

pub fn bar_kind(kind: &LimitKind) -> i32 {
    match kind {
        LimitKind::FiveHour => 0,
        LimitKind::SevenDay => 1,
        LimitKind::SevenDayModel(_) => 2,
        LimitKind::Month => 3,
    }
}

pub fn expanded_view(
    snapshot: &IslandSnapshot,
    now: DateTime<Utc>,
    rings: ShareRings,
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
    let bars = snapshot
        .bars
        .iter()
        .map(|bar| {
            let left = shown_left(100.0 - bar.remaining_percent);
            BarView {
                label: format!("Claude {}", limit_label(&bar.kind)).into(),
                left: format!("{left}% left").into(),
                kind: bar_kind(&bar.kind),
                low: left <= LOW_LEFT,
                remaining: bar.remaining_percent as f32,
                time_left: bar.time_left_percent as f32,
                resets: format_reset(bar.resets_at - now).as_str().into(),
            }
        })
        .collect();
    let (models, agents) = if rings == ShareRings::Off {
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
    let measure = match rings {
        ShareRings::Off | ShareRings::Money => Measure::Money,
        ShareRings::Tokens => Measure::Tokens,
    };
    let (model_slices, model_legend) = ring(models, true, measure);
    let (agent_slices, agent_legend) = ring(agents, false, measure);
    ExpandedView {
        rows,
        empty_text: empty_rows_text(snapshot.period).to_string(),
        bars,
        today: format_usd(snapshot.today_usd),
        week: format_usd(snapshot.week_usd),
        month: usd_text(snapshot.month_usd),
        shares_visible: !model_slices.is_empty() || !agent_slices.is_empty(),
        model_slices,
        model_legend,
        agent_slices,
        agent_legend,
    }
}

pub(super) fn slint_slice(slice: &SliceView) -> ShareSlice {
    ShareSlice {
        commands: slice.commands.as_str().into(),
        colour: slint::Color::from_rgb_u8(slice.colour.0, slice.colour.1, slice.colour.2),
    }
}

pub(super) fn slint_legend(entry: &LegendView) -> LegendEntry {
    LegendEntry {
        label: entry.label.as_str().into(),
        amount: entry.amount.as_str().into(),
        percent: entry.percent.as_str().into(),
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
