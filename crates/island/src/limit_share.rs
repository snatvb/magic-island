use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, TimeDelta, Utc};

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::session::{Answer, Provider, Session};
use magic_island_ledger::{LedgerRow, Memory, row_cost};
use magic_island_pricing::PriceTable;
use magic_island_settings::ShareWindow;

use super::SnapshotLimits;

#[cfg(test)]
mod tests;

struct LimitWeight {
    family: &'static str,
    priced_as: &'static str,
    weight: f64,
}

const LIMIT_WEIGHTS: [LimitWeight; 1] = [LimitWeight {
    family: "fable",
    priced_as: "claude-opus-5-5",
    weight: 4.0,
}];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LimitShare {
    pub week: Option<f64>,
    pub five_hour: Option<f64>,
}

impl LimitShare {
    pub fn of(self, window: ShareWindow) -> Option<f64> {
        match window {
            ShareWindow::Week => self.week,
            ShareWindow::FiveHour => self.five_hour,
            ShareWindow::Off => None,
        }
    }

    pub(super) fn plus(self, other: LimitShare) -> LimitShare {
        LimitShare {
            week: added(self.week, other.week),
            five_hour: added(self.five_hour, other.five_hour),
        }
    }
}

fn added(left: Option<f64>, right: Option<f64>) -> Option<f64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(left + right),
        (left, None) => left,
        (None, right) => right,
    }
}

#[derive(Clone, Copy)]
pub(super) struct ShareInput<'a> {
    pub(super) limits: SnapshotLimits<'a>,
    pub(super) prices: &'a PriceTable,
    pub(super) now: DateTime<Utc>,
    pub(super) memory: Memory,
}

impl ShareInput<'_> {
    fn window_start(&self, provider: Provider, kind: &LimitKind) -> Option<(f64, DateTime<Utc>)> {
        let window = limit_window(self.limits, provider, kind)?;
        let start = window.resets_at? - TimeDelta::minutes(i64::from(kind.minutes()));
        let remembered = self.memory.whole || start >= self.memory.since;
        remembered.then_some((window.used_percent, start))
    }
}

pub(super) struct LimitShares<'p> {
    weigher: Option<Weigher<'p>>,
    week: BTreeMap<Provider, f64>,
    five_hour: BTreeMap<Provider, f64>,
}

impl<'p> LimitShares<'p> {
    pub(super) fn new(sessions: &[&Session], input: ShareInput<'p>) -> LimitShares<'p> {
        if input.limits.share_window == ShareWindow::Off {
            return LimitShares {
                weigher: None,
                week: BTreeMap::new(),
                five_hour: BTreeMap::new(),
            };
        }
        let weigher = Weigher::new(input.prices);
        LimitShares {
            week: units_per_cost(sessions, &LimitKind::SevenDay, input, &weigher),
            five_hour: units_per_cost(sessions, &LimitKind::FiveHour, input, &weigher),
            weigher: Some(weigher),
        }
    }

    pub(super) fn weigher(&self) -> Option<&Weigher<'p>> {
        self.weigher.as_ref()
    }

    pub(super) fn of_spend(&self, provider: Provider, weighted_usd: f64) -> LimitShare {
        LimitShare {
            week: self.week.get(&provider).map(|rate| rate * weighted_usd),
            five_hour: self
                .five_hour
                .get(&provider)
                .map(|rate| rate * weighted_usd),
        }
    }
}

fn units_per_cost(
    sessions: &[&Session],
    kind: &LimitKind,
    input: ShareInput<'_>,
    weigher: &Weigher<'_>,
) -> BTreeMap<Provider, f64> {
    let mut windows: BTreeMap<Provider, (f64, f64)> = BTreeMap::new();
    for &session in sessions {
        let provider = session.provider();
        let Some((used_percent, start)) = input.window_start(provider, kind) else {
            continue;
        };
        let cost: f64 = session
            .answers_between(start, input.now)
            .map(|answer| weigher.answer(&answer))
            .sum();
        windows.entry(provider).or_insert((used_percent, 0.0)).1 += cost;
    }
    windows
        .into_iter()
        .filter(|(_, (_, total))| *total > 0.0)
        .map(|(provider, (used_percent, total))| (provider, used_percent / total))
        .collect()
}

fn limit_window<'a>(
    limits: SnapshotLimits<'a>,
    provider: Provider,
    kind: &LimitKind,
) -> Option<&'a LimitWindow> {
    limits
        .by_provider
        .get(&provider)?
        .iter()
        .find(|window| window.kind == *kind)
}

pub(super) struct Weigher<'p> {
    prices: &'p PriceTable,
    weights: RefCell<HashMap<String, Option<&'static LimitWeight>>>,
}

impl<'p> Weigher<'p> {
    fn new(prices: &'p PriceTable) -> Weigher<'p> {
        Weigher {
            prices,
            weights: RefCell::new(HashMap::new()),
        }
    }

    fn weight(&self, model: &str) -> Option<&'static LimitWeight> {
        if let Some(weight) = self.weights.borrow().get(model) {
            return *weight;
        }
        let weight = limit_weight(self.prices, model);
        self.weights.borrow_mut().insert(model.to_string(), weight);
        weight
    }

    fn answer(&self, answer: &Answer<'_>) -> f64 {
        self.weigh(answer, || plain_cost(self.prices, answer))
    }

    pub(super) fn weigh(&self, answer: &Answer<'_>, plain_usd: impl FnOnce() -> f64) -> f64 {
        match self.weight(answer.model) {
            Some(weight) => {
                self.prices
                    .cost_usd(weight.priced_as, answer.usage, answer.speed)
                    .unwrap_or_default()
                    * weight.weight
            }
            None => plain_usd(),
        }
    }

    pub(super) fn ledger_row(&self, row: &LedgerRow) -> f64 {
        match self.weight(&row.model) {
            Some(weight) => {
                self.prices
                    .cost_of_tokens(weight.priced_as, &row.tokens, row.speed, row.long_context)
                    .unwrap_or_default()
                    * weight.weight
            }
            None => row_cost(self.prices, row),
        }
    }
}

pub(super) fn plain_cost(prices: &PriceTable, answer: &Answer<'_>) -> f64 {
    prices
        .cost_with_report(answer.model, answer.usage, answer.speed, answer.reported)
        .unwrap_or_default()
}

fn limit_weight(prices: &PriceTable, model: &str) -> Option<&'static LimitWeight> {
    let model = prices.group_of(model).unwrap_or(model);
    let family = prices.family_of(model)?;
    LIMIT_WEIGHTS.iter().find(|weight| weight.family == family)
}

#[cfg(test)]
mod critic_probe;
