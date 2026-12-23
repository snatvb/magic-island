use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};

use magic_island_domain::session::Provider;
use magic_island_island::{
    Collapsed, IslandSnapshot, SeenMachine, SessionRow, Share, listed, sorted_shares,
};
use magic_island_protocol::ChoiceSwitches;
use magic_island_settings::{
    CountedMachines, MACHINES_IN_ISLAND, MACHINES_IN_ROWS, MACHINES_IN_TOTALS, MachineIcon,
};

use crate::registry::key_of;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    pub island: CountedMachines,
    pub rows: CountedMachines,
    pub totals: CountedMachines,
}

impl Counted {
    pub fn chosen(choices: &ChoiceSwitches) -> Counted {
        Counted {
            island: choices.get(&MACHINES_IN_ISLAND),
            rows: choices.get(&MACHINES_IN_ROWS),
            totals: choices.get(&MACHINES_IN_TOTALS),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Machine<'a> {
    pub name: &'a str,
    pub icon: MachineIcon,
    pub snapshot: &'a IslandSnapshot,
    pub gone_at: Option<DateTime<Utc>>,
}

pub fn merged<'a>(
    own: Machine<'a>,
    peers: impl IntoIterator<Item = Machine<'a>>,
    counted: Counted,
) -> IslandSnapshot {
    let peers: Vec<Machine> = peers.into_iter().collect();
    let only_own = [own.snapshot];
    let everyone: Vec<&IslandSnapshot> = only_own
        .into_iter()
        .chain(peers.iter().map(|peer| peer.snapshot))
        .collect();
    let counted_in = |choice| match choice {
        CountedMachines::Own => &only_own[..],
        CountedMachines::All => &everyone[..],
    };
    let island = counted_in(counted.island);
    let totals = counted_in(counted.totals);
    let shown_peers = match counted.rows {
        CountedMachines::Own => &[][..],
        CountedMachines::All => &peers[..],
    };
    IslandSnapshot {
        collapsed: merged_collapsed(island),
        live_tokens_per_second: sum_of_known(island, |machine| machine.live_tokens_per_second),
        combined: sum_of_known(island, |machine| machine.combined),
        period: own.snapshot.period,
        rows: listed(rows_of_all(own.snapshot, shown_peers)),
        machines: seen_machines(own, shown_peers),
        limit_groups: own.snapshot.limit_groups.clone(),
        own_machine: None,
        other_limits: Vec::new(),
        rings: own.snapshot.rings.clone(),
        today_usd: order_free_sum(totals.iter().map(|machine| machine.today_usd)),
        week_usd: order_free_sum(totals.iter().map(|machine| machine.week_usd)),
        month_usd: sum_if_all_known(totals.iter().map(|machine| machine.month_usd)),
        today_models: merged_shares(totals, |machine| &machine.today_models),
        today_agents: merged_shares(totals, |machine| &machine.today_agents),
        week_models: merged_shares(totals, |machine| &machine.week_models),
        week_agents: merged_shares(totals, |machine| &machine.week_agents),
        month_models: merged_shares(totals, |machine| &machine.month_models),
        month_agents: merged_shares(totals, |machine| &machine.month_agents),
        unpriced_models: union(&everyone, |machine| &machine.unpriced_models),
        models_seen: union(&everyone, |machine| &machine.models_seen),
        reported_models: union(&everyone, |machine| &machine.reported_models),
    }
}

fn seen_machines(own: Machine, peers: &[Machine]) -> Vec<SeenMachine> {
    if peers.is_empty() {
        return Vec::new();
    }
    let mut peers = peers.to_vec();
    peers.sort_by_cached_key(|peer| key_of(peer.name));
    std::iter::once(own)
        .chain(peers)
        .map(|machine| SeenMachine {
            name: machine.name.to_string(),
            icon: machine.icon,
            running: running_count(machine.snapshot),
            today_usd: machine.snapshot.today_usd,
            gone_at: machine.gone_at,
        })
        .collect()
}

pub(crate) fn running_count(snapshot: &IslandSnapshot) -> usize {
    match snapshot.collapsed {
        Collapsed::Running { count, .. } => count,
        Collapsed::Idle { .. } => 0,
    }
}

fn rows_of_all(own: &IslandSnapshot, peers: &[Machine]) -> Vec<SessionRow> {
    let mut rows = own.rows.clone();
    for peer in peers {
        rows.extend(rows_of_peer(peer.name, peer.snapshot.rows.clone()));
    }
    rows
}

fn rows_of_peer(machine: &str, rows: Vec<SessionRow>) -> Vec<SessionRow> {
    rows.into_iter()
        .map(|row| SessionRow {
            id: format!("{machine}/{}", row.id),
            machine: Some(machine.to_string()),
            children: rows_of_peer(machine, row.children),
            ..row
        })
        .collect()
}

fn merged_collapsed(machines: &[&IslandSnapshot]) -> Collapsed {
    let mut running_providers: BTreeSet<Provider> = BTreeSet::new();
    let mut running_usd = Vec::new();
    let mut running_count: usize = 0;
    let mut idle_usd = Vec::new();
    for machine in machines {
        match &machine.collapsed {
            Collapsed::Running {
                providers,
                total_usd,
                count,
            } => {
                running_providers.extend(providers);
                running_usd.push(*total_usd);
                running_count = running_count.saturating_add(*count);
            }
            Collapsed::Idle { usd } => idle_usd.push(*usd),
        }
    }
    if running_usd.is_empty() {
        Collapsed::Idle {
            usd: sum_if_all_known(idle_usd),
        }
    } else {
        Collapsed::Running {
            providers: running_providers.into_iter().collect(),
            total_usd: order_free_sum(running_usd),
            count: running_count,
        }
    }
}

fn merged_shares(
    machines: &[&IslandSnapshot],
    shares_of: fn(&IslandSnapshot) -> &[Share],
) -> Vec<Share> {
    let mut totals: BTreeMap<(Provider, &str), (Vec<f64>, u64)> = BTreeMap::new();
    for share in machines.iter().flat_map(|machine| shares_of(machine)) {
        let (usd, tokens) = totals.entry((share.provider, &share.label)).or_default();
        usd.push(share.usd);
        *tokens = tokens.saturating_add(share.tokens);
    }
    sorted_shares(
        totals
            .into_iter()
            .map(|((provider, label), (usd, tokens))| Share {
                label: label.to_string(),
                provider,
                usd: order_free_sum(usd),
                tokens,
            }),
    )
}

fn union(
    machines: &[&IslandSnapshot],
    models_of: fn(&IslandSnapshot) -> &BTreeSet<String>,
) -> BTreeSet<String> {
    machines
        .iter()
        .flat_map(|machine| models_of(machine))
        .cloned()
        .collect()
}

fn sum_of_known(
    machines: &[&IslandSnapshot],
    speed_of: fn(&IslandSnapshot) -> Option<f64>,
) -> Option<f64> {
    let known: Vec<f64> = machines
        .iter()
        .filter_map(|machine| speed_of(machine))
        .collect();
    (!known.is_empty()).then(|| order_free_sum(known))
}

fn sum_if_all_known(values: impl IntoIterator<Item = Option<f64>>) -> Option<f64> {
    values
        .into_iter()
        .collect::<Option<Vec<f64>>>()
        .map(order_free_sum)
}

fn order_free_sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.into_iter().collect();
    values.sort_by(f64::total_cmp);
    values.into_iter().sum()
}
