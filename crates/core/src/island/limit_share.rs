use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, TimeDelta, Utc};

use crate::limits::{LimitKind, LimitWindow};
use crate::pricing::PriceTable;
use crate::session::{Answer, Provider, Session};
use crate::settings::ShareWindow;

use super::threads::{SessionKey, session_key};
use super::{Memory, SnapshotLimits};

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

pub(super) struct LimitShares<'s> {
    week: WindowShares<'s>,
    five_hour: WindowShares<'s>,
}

impl<'s> LimitShares<'s> {
    pub(super) fn new(sessions: &[&'s Session], input: ShareInput<'_>) -> LimitShares<'s> {
        if input.limits.share_window == ShareWindow::Off {
            return LimitShares {
                week: WindowShares::empty(),
                five_hour: WindowShares::empty(),
            };
        }
        let mut pricer = Pricer::new(input.prices);
        LimitShares {
            week: WindowShares::new(sessions, &LimitKind::SevenDay, input, &mut pricer),
            five_hour: WindowShares::new(sessions, &LimitKind::FiveHour, input, &mut pricer),
        }
    }

    pub(super) fn of_thread(&self, members: &[&Session]) -> LimitShare {
        LimitShare {
            week: self.week.of_thread(members),
            five_hour: self.five_hour.of_thread(members),
        }
    }
}

struct ProviderWindow {
    used_percent: f64,
    total_cost: f64,
}

struct WindowShares<'s> {
    windows: BTreeMap<Provider, ProviderWindow>,
    costs: HashMap<SessionKey<'s>, f64>,
}

impl<'s> WindowShares<'s> {
    fn empty() -> WindowShares<'s> {
        WindowShares {
            windows: BTreeMap::new(),
            costs: HashMap::new(),
        }
    }

    fn new(
        sessions: &[&'s Session],
        kind: &LimitKind,
        input: ShareInput<'_>,
        pricer: &mut Pricer<'_, 's>,
    ) -> WindowShares<'s> {
        let mut shares = WindowShares::empty();
        for &session in sessions {
            let provider = session.provider();
            let Some((used_percent, start)) = input.window_start(provider, kind) else {
                continue;
            };
            let cost: f64 = session
                .answers_between(start, input.now)
                .map(|answer| pricer.cost(&answer))
                .sum();
            shares
                .windows
                .entry(provider)
                .or_insert(ProviderWindow {
                    used_percent,
                    total_cost: 0.0,
                })
                .total_cost += cost;
            shares.costs.insert(session_key(session), cost);
        }
        shares
    }

    fn of_thread(&self, members: &[&Session]) -> Option<f64> {
        members
            .iter()
            .filter_map(|member| self.of_session(member))
            .reduce(|total, share| total + share)
    }

    fn of_session(&self, session: &Session) -> Option<f64> {
        let cost = self.costs.get(&session_key(session))?;
        let window = self.windows.get(&session.provider())?;
        (window.total_cost > 0.0).then(|| window.used_percent * cost / window.total_cost)
    }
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

struct Pricer<'p, 's> {
    prices: &'p PriceTable,
    weights: HashMap<&'s str, Option<&'static LimitWeight>>,
}

impl<'p, 's> Pricer<'p, 's> {
    fn new(prices: &'p PriceTable) -> Pricer<'p, 's> {
        Pricer {
            prices,
            weights: HashMap::new(),
        }
    }

    fn cost(&mut self, answer: &Answer<'s>) -> f64 {
        let prices = self.prices;
        let weight = *self
            .weights
            .entry(answer.model)
            .or_insert_with(|| limit_weight(prices, answer.model));
        let cost = match weight {
            Some(weight) => prices
                .cost_usd(weight.priced_as, answer.usage, answer.speed)
                .map(|usd| usd * weight.weight),
            None => {
                prices.cost_with_report(answer.model, answer.usage, answer.speed, answer.reported)
            }
        };
        cost.unwrap_or_default()
    }
}

fn limit_weight(prices: &PriceTable, model: &str) -> Option<&'static LimitWeight> {
    let family = prices.family_of(model)?;
    LIMIT_WEIGHTS.iter().find(|weight| weight.family == family)
}
