use magic_island_domain::session::Provider;
use magic_island_island::Share;
use magic_island_settings::ShareRings;
use magic_island_ui_kit::agent_colour;

use super::{LegendView, MODEL_COLOURS, OTHER_COLOUR, SliceView, amount_text, total_text};

pub(super) const OUTER: f64 = 20.0;
pub(super) const INNER: f64 = 13.0;

const FULL_RING_FROM: f64 = 359.99;

fn coordinate(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn point(radius: f64, degrees: f64) -> (f64, f64) {
    let radians = degrees.to_radians();
    (
        OUTER + radius * radians.sin(),
        OUTER - radius * radians.cos(),
    )
}

fn sector_path(start: f64, end: f64) -> String {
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

fn full_ring_path() -> String {
    "M 20 0 A 20 20 0 1 1 20 40 A 20 20 0 1 1 20 0 M 20 7 A 13 13 0 1 0 20 33 A 13 13 0 1 0 20 7 Z"
        .to_string()
}

fn same_point(from: (f64, f64), to: (f64, f64)) -> bool {
    (coordinate(from.0), coordinate(from.1)) == (coordinate(to.0), coordinate(to.1))
}

fn slice_invisible(start: f64, sweep: f64) -> bool {
    same_point(point(OUTER, start), point(OUTER, start + sweep))
        && same_point(point(INNER, start), point(INNER, start + sweep))
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::bridge) enum Measure {
    Money,
    Tokens,
}

pub(super) fn measure_of(rings: ShareRings) -> Measure {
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

fn entry_colour(colour: (u8, u8, u8), label: &str, model: bool) -> (u8, u8, u8) {
    if model {
        return colour;
    }
    Provider::ALL
        .into_iter()
        .find(|provider| provider.name() == label)
        .map_or(colour, agent_colour::rgb)
}

fn ordered_shares(shares: &[Share], measure: Measure) -> Vec<&Share> {
    let mut ordered: Vec<&Share> = shares.iter().collect();
    if measure == Measure::Tokens {
        ordered.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.label.cmp(&b.label)));
    }
    ordered
}

fn displayed_entries(shares: &[&Share], measure: Measure, model: bool) -> Vec<Displayed> {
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

fn percent_of(value: f64, total: f64) -> String {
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

pub(in crate::bridge) fn slices_from_sweeps(
    sweeps: &[f64],
    colours: &[(u8, u8, u8)],
) -> Vec<SliceView> {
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
