use std::collections::BTreeMap;

use crate::{LimitBar, LimitGroup};
use magic_island_domain::limits::LimitKind;
use magic_island_domain::session::Provider;
use magic_island_settings::{AlertWindow, LimitAlerts};

pub const REARM_MARGIN: f64 = 5.0;

#[derive(Clone, Debug, PartialEq)]
pub struct LimitAlert {
    pub provider: Provider,
    pub bar: LimitBar,
    pub threshold: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Armed,
    Fired,
}

type Phases = BTreeMap<u8, Phase>;

#[derive(Debug, Default)]
pub struct AlertWatch {
    phases: BTreeMap<(Provider, LimitKind), Phases>,
}

impl AlertWatch {
    pub fn observe(&mut self, groups: &[LimitGroup], alerts: &LimitAlerts) -> Vec<LimitAlert> {
        let mut next = BTreeMap::new();
        let mut fired = Vec::new();
        for group in groups {
            for bar in &group.bars {
                let key = (group.provider, bar.kind.clone());
                let thresholds = alerts.thresholds(AlertWindow::of(&bar.kind));
                let (phases, crossed) =
                    advance(self.phases.get(&key), bar.remaining_percent, &thresholds);
                fired.extend(crossed.map(|threshold| LimitAlert {
                    provider: group.provider,
                    bar: bar.clone(),
                    threshold,
                }));
                next.insert(key, phases);
            }
        }
        self.phases = next;
        fired.sort_by_key(|alert| (alert.provider, alert.bar.kind.clone()));
        fired
    }
}

fn advance(previous: Option<&Phases>, remaining: f64, thresholds: &[u8]) -> (Phases, Option<u8>) {
    let mut phases = Phases::new();
    let mut crossed = Vec::new();
    for &threshold in thresholds {
        let before = previous.and_then(|map| map.get(&threshold)).copied();
        let (phase, did_cross) = step(before, remaining, threshold);
        phases.insert(threshold, phase);
        crossed.extend(did_cross.then_some(threshold));
    }
    (phases, crossed.into_iter().min())
}

fn step(before: Option<Phase>, remaining: f64, threshold: u8) -> (Phase, bool) {
    let limit = f64::from(threshold);
    match before {
        None if remaining > limit => (Phase::Armed, false),
        None => (Phase::Fired, false),
        Some(Phase::Armed) if remaining <= limit => (Phase::Fired, true),
        Some(Phase::Armed) => (Phase::Armed, false),
        Some(Phase::Fired) if remaining > limit + REARM_MARGIN => (Phase::Armed, false),
        Some(Phase::Fired) => (Phase::Fired, false),
    }
}

#[cfg(test)]
mod tests;
