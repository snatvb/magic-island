use std::collections::BTreeMap;

use magic_island_domain::session::Provider;
use magic_island_island::Share;
use magic_island_settings::ShareRings;
use magic_island_ui_kit::agent_colour::{ModelShades, Rgb};

use super::{LegendView, OTHER_COLOUR, SliceView, amount_text, total_text};

pub(super) const OUTER: f64 = 20.0;
pub(super) const INNER: f64 = 13.0;

const SECTOR_GAP: f64 = 1.0;
const MAX_ENTRIES: usize = 4;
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

struct Arc {
    start: f64,
    end: f64,
    radius: f64,
}

impl Arc {
    fn inside_gaps(start: f64, sweep: f64, radius: f64) -> Arc {
        let half_gap = (SECTOR_GAP / 2.0 / radius).asin().to_degrees();
        let trim = half_gap.min(sweep / 4.0);
        Arc {
            start: start + trim,
            end: start + sweep - trim,
            radius,
        }
    }

    fn large_flag(&self) -> u8 {
        u8::from(self.end - self.start > 180.0)
    }

    fn ends(&self) -> [String; 2] {
        [self.start, self.end].map(|degrees| {
            let (x, y) = point(self.radius, degrees);
            format!("{} {}", coordinate(x), coordinate(y))
        })
    }

    fn is_a_point(&self) -> bool {
        let [start, end] = self.ends();
        start == end
    }
}

fn sector_path(start: f64, sweep: f64) -> Option<String> {
    let outer = Arc::inside_gaps(start, sweep, OUTER);
    let inner = Arc::inside_gaps(start, sweep, INNER);
    if outer.is_a_point() && inner.is_a_point() {
        return None;
    }
    let [outer_start, outer_end] = outer.ends();
    let [inner_start, inner_end] = inner.ends();
    Some(format!(
        "M {outer_start} A 20 20 0 {} 1 {outer_end} L {inner_end} A 13 13 0 {} 0 {inner_start} Z",
        outer.large_flag(),
        inner.large_flag(),
    ))
}

fn full_ring_path() -> String {
    "M 20 0 A 20 20 0 1 1 20 40 A 20 20 0 1 1 20 0 M 20 7 A 13 13 0 1 0 20 33 A 13 13 0 1 0 20 7 Z"
        .to_string()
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
    colour: Rgb,
}

pub(super) fn measure_value(share: &Share, measure: Measure) -> f64 {
    match measure {
        Measure::Money => share.usd,
        Measure::Tokens => share.tokens as f64,
    }
}

struct NamedShare<'a> {
    share: &'a Share,
    colour: Rgb,
}

fn counted_shares(shares: &[Share], setting: Measure) -> Vec<&Share> {
    let mut counted: Vec<&Share> = shares
        .iter()
        .filter(|share| measure_value(share, setting) > 0.0)
        .collect();
    if setting == Measure::Tokens {
        counted.sort_by(|a, b| b.tokens.cmp(&a.tokens).then_with(|| a.label.cmp(&b.label)));
    }
    counted
}

fn named_shares<'a>(counted: &[&'a Share], setting: Measure) -> Vec<NamedShare<'a>> {
    let named_count = if counted.len() <= MAX_ENTRIES {
        counted.len()
    } else {
        MAX_ENTRIES - 1
    };
    let mut shades = ModelShades::default();
    let mut named: Vec<NamedShare> = counted[..named_count]
        .iter()
        .map(|share| NamedShare {
            share,
            colour: shades.take(share.provider),
        })
        .collect();
    let mut agent_totals: BTreeMap<Provider, f64> = BTreeMap::new();
    for share in counted {
        *agent_totals.entry(share.provider).or_default() += measure_value(share, setting);
    }
    named.sort_by(|a, b| {
        let (a, b) = (a.share.provider, b.share.provider);
        agent_totals[&b]
            .total_cmp(&agent_totals[&a])
            .then_with(|| a.cmp(&b))
    });
    named
}

fn position_of(named: &[NamedShare], share: &Share) -> Option<usize> {
    named
        .iter()
        .position(|entry| std::ptr::eq(entry.share, share))
}

fn displayed_entries(shares: &[Share], shown: Measure, setting: Measure) -> Vec<Displayed> {
    let counted = counted_shares(shares, setting);
    let Some(smallest) = counted.last() else {
        return Vec::new();
    };
    let named = named_shares(&counted, setting);
    let mut entries: Vec<Displayed> = named
        .iter()
        .map(|entry| Displayed {
            label: entry.share.label.clone(),
            value: measure_value(entry.share, shown),
            colour: entry.colour,
        })
        .collect();
    let unnamed: f64 = shares
        .iter()
        .filter(|share| position_of(&named, share).is_none())
        .map(|share| measure_value(share, shown))
        .sum();
    if named.len() == MAX_ENTRIES && unnamed > 0.0 {
        if let Some(index) = position_of(&named, smallest) {
            entries[index] = other(entries[index].value + unnamed);
        }
    } else if named.len() < counted.len() || unnamed > 0.0 {
        entries.push(other(unnamed));
    }
    entries
}

fn other(value: f64) -> Displayed {
    Displayed {
        label: "Other".to_string(),
        value,
        colour: OTHER_COLOUR,
    }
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

pub(in crate::bridge) fn slices_from_sweeps(sweeps: &[f64], colours: &[Rgb]) -> Vec<SliceView> {
    let mut slices = Vec::new();
    let mut start = 0.0;
    for (index, sweep) in sweeps.iter().enumerate() {
        let colour = colours.get(index).copied().unwrap_or(OTHER_COLOUR);
        if *sweep >= FULL_RING_FROM {
            slices.push(SliceView {
                commands: full_ring_path(),
                colour,
            });
        } else if let Some(commands) = sector_path(start, *sweep) {
            slices.push(SliceView { commands, colour });
        }
        start += sweep;
    }
    slices
}

#[derive(Default)]
pub(super) struct RingOutput {
    pub(super) slices: Vec<SliceView>,
    pub(super) legend: Vec<LegendView>,
    pub(super) sweeps: Vec<f64>,
    pub(super) total: String,
    pub(super) visible: bool,
}

pub(super) fn ring(shares: &[Share], shown: Measure, setting: Measure) -> RingOutput {
    let entries = displayed_entries(shares, shown, setting);
    if entries.is_empty() {
        return RingOutput::default();
    }
    let total: f64 = entries.iter().map(|entry| entry.value).sum();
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
    let colours: Vec<Rgb> = entries.iter().map(|entry| entry.colour).collect();
    let legend = entries
        .iter()
        .map(|entry| LegendView {
            label: entry.label.clone(),
            amount: amount_text(entry.value, shown),
            percent: percent_shown(entry.value, total),
            colour: entry.colour,
        })
        .collect();
    RingOutput {
        slices: slices_from_sweeps(&sweeps, &colours),
        legend,
        sweeps,
        total: total_text(total, shown),
        visible: true,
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
        .min(MAX_ENTRIES)
}

fn flipped_rows(shares: &[Share], setting: Measure) -> usize {
    let counted = plain_rows(shares, setting);
    if counted == MAX_ENTRIES {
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
