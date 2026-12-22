use std::collections::{BTreeMap, BTreeSet};

use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, IslandSnapshot, SessionRow, Share, listed, sorted_shares};

#[cfg(test)]
mod tests;

pub fn merged<'a>(
    own: &IslandSnapshot,
    peers: impl IntoIterator<Item = (&'a str, &'a IslandSnapshot)>,
) -> IslandSnapshot {
    let mut machines = vec![own];
    let mut rows = own.rows.clone();
    for (machine, snapshot) in peers {
        machines.push(snapshot);
        rows.extend(rows_of_machine(machine, snapshot.rows.clone()));
    }
    IslandSnapshot {
        collapsed: merged_collapsed(&machines),
        live_tokens_per_second: sum_of_known(&machines, |machine| machine.live_tokens_per_second),
        combined: sum_of_known(&machines, |machine| machine.combined),
        period: own.period,
        rows: listed(rows),
        limit_groups: own.limit_groups.clone(),
        rings: own.rings.clone(),
        today_usd: order_free_sum(machines.iter().map(|machine| machine.today_usd)),
        week_usd: order_free_sum(machines.iter().map(|machine| machine.week_usd)),
        month_usd: sum_if_all_known(machines.iter().map(|machine| machine.month_usd)),
        today_models: merged_shares(&machines, |machine| &machine.today_models),
        today_agents: merged_shares(&machines, |machine| &machine.today_agents),
        week_models: merged_shares(&machines, |machine| &machine.week_models),
        week_agents: merged_shares(&machines, |machine| &machine.week_agents),
        month_models: merged_shares(&machines, |machine| &machine.month_models),
        month_agents: merged_shares(&machines, |machine| &machine.month_agents),
        unpriced_models: union(&machines, |machine| &machine.unpriced_models),
        models_seen: union(&machines, |machine| &machine.models_seen),
        reported_models: union(&machines, |machine| &machine.reported_models),
    }
}

fn rows_of_machine(machine: &str, rows: Vec<SessionRow>) -> Vec<SessionRow> {
    rows.into_iter()
        .map(|row| SessionRow {
            id: format!("{machine}/{}", row.id),
            children: rows_of_machine(machine, row.children),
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
