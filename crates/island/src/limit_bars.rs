use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};

use magic_island_domain::limits::{LimitKind, LimitWindow, PaceVerdict, most_spent, pace};
use magic_island_domain::session::Provider;
use magic_island_settings::{MachineIcon, ShareWindow};

use super::IslandSnapshot;

#[derive(Clone, Debug, PartialEq)]
pub struct LimitBar {
    pub kind: LimitKind,
    pub remaining_percent: f64,
    pub time_left_percent: f64,
    pub verdict: PaceVerdict,
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitRing {
    pub kind: LimitKind,
    pub used_percent: f64,
    pub time_left_percent: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitRings {
    pub five_hour: Option<LimitRing>,
    pub week: Option<LimitRing>,
    pub fuller: Option<LimitRing>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitGroup {
    pub provider: Provider,
    pub bars: Vec<LimitBar>,
    pub problem: Option<String>,
}

impl LimitGroup {
    pub fn new(provider: Provider, bars: Vec<LimitBar>) -> LimitGroup {
        LimitGroup {
            provider,
            bars,
            problem: None,
        }
    }

    pub fn plan_bars(&self) -> impl Iterator<Item = &LimitBar> {
        self.bars.iter().filter(|bar| !bar.kind.per_model())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineLimits {
    pub provider: Provider,
    pub windows: Vec<LimitWindow>,
}

impl MachineLimits {
    pub fn group(&self, now: DateTime<Utc>) -> LimitGroup {
        LimitGroup::new(self.provider, provider_bars(&self.windows, now))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct OtherLimits {
    pub machine: String,
    pub icon: MachineIcon,
    pub limits: MachineLimits,
    pub repeats: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineGroup {
    pub machine: Option<String>,
    pub group: LimitGroup,
}

impl MachineGroup {
    pub fn own(group: &LimitGroup) -> MachineGroup {
        MachineGroup {
            machine: None,
            group: group.clone(),
        }
    }
}

impl IslandSnapshot {
    pub fn limit_groups_of_all(&self, now: DateTime<Utc>) -> Vec<MachineGroup> {
        let first_told = self.other_limits.iter().filter(|other| !other.repeats);
        let others = first_told.map(|other| MachineGroup {
            machine: Some(other.machine.clone()),
            group: other.limits.group(now),
        });
        let own = self.limit_groups.iter().map(MachineGroup::own);
        own.chain(others).collect()
    }

    pub fn tell_machines_apart(&self, mut groups: Vec<MachineGroup>) -> Vec<MachineGroup> {
        let elsewhere: BTreeSet<Provider> = groups
            .iter()
            .filter(|group| group.machine.is_some())
            .map(|group| group.group.provider)
            .collect();
        for group in &mut groups {
            if group.machine.is_none() && elsewhere.contains(&group.group.provider) {
                group.machine.clone_from(&self.own_machine);
            }
        }
        groups
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SnapshotLimits<'a> {
    pub by_provider: &'a BTreeMap<Provider, Vec<LimitWindow>>,
    pub problems: &'a BTreeMap<Provider, String>,
    pub rings_from: Option<Provider>,
    pub share_window: ShareWindow,
}

static NO_LIMITS: BTreeMap<Provider, Vec<LimitWindow>> = BTreeMap::new();
static NO_PROBLEMS: BTreeMap<Provider, String> = BTreeMap::new();

impl Default for SnapshotLimits<'_> {
    fn default() -> Self {
        SnapshotLimits {
            by_provider: &NO_LIMITS,
            problems: &NO_PROBLEMS,
            rings_from: None,
            share_window: ShareWindow::default(),
        }
    }
}

const PLAN_KINDS: [LimitKind; 3] = [LimitKind::FiveHour, LimitKind::SevenDay, LimitKind::Month];

impl SnapshotLimits<'_> {
    pub(super) fn groups(&self, now: DateTime<Utc>) -> Vec<LimitGroup> {
        Provider::ALL
            .into_iter()
            .filter_map(|provider| self.group(provider, now))
            .collect()
    }

    fn group(&self, provider: Provider, now: DateTime<Utc>) -> Option<LimitGroup> {
        let windows = self
            .by_provider
            .get(&provider)
            .map_or(&[][..], Vec::as_slice);
        let problem = self.problems.get(&provider);
        if windows.is_empty() && problem.is_none() {
            return None;
        }
        let mut group = LimitGroup::new(provider, provider_bars(windows, now));
        group.problem = problem.cloned();
        Some(group)
    }

    pub(super) fn rings(&self, now: DateTime<Utc>) -> LimitRings {
        let windows = self
            .rings_from
            .and_then(|provider| self.by_provider.get(&provider))
            .map_or(&[][..], Vec::as_slice);
        let fullest = |wanted: fn(&LimitKind) -> bool| -> Option<LimitRing> {
            let same_kind: Vec<LimitWindow> = windows
                .iter()
                .filter(|window| wanted(&window.kind))
                .cloned()
                .collect();
            most_spent(&same_kind).map(|window| limit_ring(window, now))
        };
        LimitRings {
            five_hour: fullest(|kind| *kind == LimitKind::FiveHour),
            week: fullest(|kind| *kind == LimitKind::SevenDay).or_else(|| fullest(is_month)),
            fuller: most_spent(windows).map(|window| limit_ring(window, now)),
        }
    }
}

fn is_month(kind: &LimitKind) -> bool {
    matches!(kind, LimitKind::Month | LimitKind::MonthPool(_))
}

fn provider_bars(windows: &[LimitWindow], now: DateTime<Utc>) -> Vec<LimitBar> {
    let plan = PLAN_KINDS.iter().filter_map(|kind| {
        windows
            .iter()
            .find(|window| window.kind == *kind)
            .map(|window| limit_bar(window, now))
    });
    let pools = windows
        .iter()
        .filter(|window| matches!(window.kind, LimitKind::MonthPool(_)))
        .map(|window| limit_bar(window, now));
    let per_model = windows
        .iter()
        .filter(|window| window.kind.per_model())
        .map(|window| limit_bar(window, now));
    plan.chain(pools).chain(per_model).collect()
}

fn limit_bar(window: &LimitWindow, now: DateTime<Utc>) -> LimitBar {
    let computed = pace(window, now);
    LimitBar {
        kind: window.kind.clone(),
        remaining_percent: computed.remaining_percent,
        time_left_percent: computed.time_left_percent,
        verdict: computed.verdict,
        resets_at: window.resets_at,
    }
}

fn limit_ring(window: &LimitWindow, now: DateTime<Utc>) -> LimitRing {
    LimitRing {
        kind: window.kind.clone(),
        used_percent: window.used_percent,
        time_left_percent: pace(window, now).time_left_percent,
    }
}
