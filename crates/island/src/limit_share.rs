use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, TimeDelta, Utc};

use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::session::{Answer, Provider, Session};
use magic_island_ledger::{LedgerRow, Memory, row_cost_with};
use magic_island_pricing::{BuiltinPricing, ModelPricing, PriceTable};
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
            .map(|answer| weigher.answer_cost(&answer).weighted)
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

#[derive(Clone, Copy)]
struct ModelCost<'p> {
    plain: ModelPricing<'p>,
    weighted: Option<WeightedCost<'p>>,
}

#[derive(Clone, Copy)]
struct WeightedCost<'p> {
    factor: f64,
    answer_priced: ModelPricing<'p>,
    row_priced: BuiltinPricing<'p>,
}

impl<'p> ModelCost<'p> {
    fn new(prices: &'p PriceTable, model: &str) -> ModelCost<'p> {
        ModelCost {
            plain: prices.model_pricing(model),
            weighted: limit_weight(prices, model).map(|weight| WeightedCost {
                factor: weight.weight,
                answer_priced: prices.model_pricing(weight.priced_as),
                row_priced: prices.builtin_model_pricing(weight.priced_as),
            }),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct AnswerCost {
    pub(super) plain: f64,
    pub(super) weighted: f64,
}

pub(super) struct Weigher<'p> {
    prices: &'p PriceTable,
    models: RefCell<HashMap<String, ModelCost<'p>>>,
}

impl<'p> Weigher<'p> {
    fn new(prices: &'p PriceTable) -> Weigher<'p> {
        Weigher {
            prices,
            models: RefCell::new(HashMap::new()),
        }
    }

    fn model(&self, model: &str) -> ModelCost<'p> {
        if let Some(cost) = self.models.borrow().get(model) {
            return *cost;
        }
        let cost = ModelCost::new(self.prices, model);
        self.models.borrow_mut().insert(model.to_string(), cost);
        cost
    }

    pub(super) fn answer_cost(&self, answer: &Answer<'_>) -> AnswerCost {
        let model = self.model(answer.model);
        let plain = model
            .plain
            .cost_with_report(answer.usage, answer.speed, answer.reported)
            .unwrap_or_default();
        let weighted = match model.weighted {
            Some(weighted) => {
                weighted
                    .answer_priced
                    .cost_usd(answer.usage, answer.speed)
                    .unwrap_or_default()
                    * weighted.factor
            }
            None => plain,
        };
        AnswerCost { plain, weighted }
    }

    pub(super) fn ledger_row(&self, row: &LedgerRow) -> f64 {
        let model = self.model(&row.model);
        match model.weighted {
            Some(weighted) => {
                weighted
                    .row_priced
                    .cost_as(&row.tokens, row.speed, row.long_context)
                    .unwrap_or_default()
                    * weighted.factor
            }
            None => row_cost_with(model.plain, row),
        }
    }
}

fn limit_weight(prices: &PriceTable, model: &str) -> Option<&'static LimitWeight> {
    let model = prices.group_of(model).unwrap_or(model);
    let family = prices.family_of(model)?;
    LIMIT_WEIGHTS.iter().find(|weight| weight.family == family)
}
