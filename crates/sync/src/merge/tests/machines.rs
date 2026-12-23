use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, SeenMachine};
use magic_island_protocol::ChoiceSwitches;
use magic_island_settings::{
    CountedMachines, MACHINES_IN_ISLAND, MACHINES_IN_ROWS, MACHINES_IN_TOTALS, MachineIcon,
};

use super::{idle, limited_snapshot, running, running_row, with_rows};
use crate::fixtures::{NOW_MILLIS, at, full_snapshot, idle_snapshot, machine, words};
use crate::merge::{Counted, Machine, merged};

const ALL: CountedMachines = CountedMachines::All;
const OWN: CountedMachines = CountedMachines::Own;

fn seen(name: &str, running: usize, today_usd: f64) -> SeenMachine {
    SeenMachine {
        name: name.to_string(),
        icon: MachineIcon::default(),
        running,
        today_usd,
        gone_at: None,
    }
}

#[test]
fn this_machine_stands_first_and_the_others_by_name() {
    let own = IslandSnapshot {
        today_usd: 1.0,
        ..idle_snapshot()
    };
    let busy = IslandSnapshot {
        collapsed: running(&[Provider::Claude], 9.0, 4),
        today_usd: 2.0,
        ..idle_snapshot()
    };
    let gone = Machine {
        gone_at: Some(at(NOW_MILLIS)),
        ..machine("apple", &own)
    };
    let peers = [machine("zoo", &own), machine("Mac", &busy), gone];
    let expected = [
        seen("work-pc", 0, 1.0),
        SeenMachine {
            gone_at: Some(at(NOW_MILLIS)),
            ..seen("apple", 0, 1.0)
        },
        seen("Mac", 4, 2.0),
        seen("zoo", 0, 1.0),
    ];
    let total = merged(machine("work-pc", &own), peers, Counted::default());
    assert_eq!(total.machines, expected);
}

#[test]
fn a_row_knows_the_machine_it_came_from() {
    let own = with_rows(vec![running_row("mine", 2.0)]);
    let peer = with_rows(vec![running_row("theirs", 1.0)]);
    let total = merged(
        machine("work-pc", &own),
        [machine("mac", &peer)],
        Counted::default(),
    );
    let machines: Vec<Option<&str>> = total
        .rows
        .iter()
        .map(|row| row.machine.as_deref())
        .collect();
    assert_eq!(machines, [None, Some("mac")]);
}

#[test]
fn each_choice_leaves_only_its_part_to_this_machine() {
    let own = IslandSnapshot {
        unpriced_models: words(&["own"]),
        models_seen: words(&["own"]),
        reported_models: words(&["own"]),
        ..limited_snapshot(Provider::Claude, 40.0)
    };
    let peer = IslandSnapshot {
        collapsed: running(&[Provider::Codex], 7.0, 2),
        ..full_snapshot()
    };
    let total = |island, rows, totals| {
        merged(
            machine("work-pc", &own),
            [machine("mac", &peer)],
            Counted {
                island,
                rows,
                totals,
            },
        )
    };
    let everything = total(ALL, ALL, ALL);
    assert_ne!(everything.collapsed, own.collapsed);

    let own_island = IslandSnapshot {
        collapsed: own.collapsed.clone(),
        live_tokens_per_second: own.live_tokens_per_second,
        combined: own.combined,
        ..everything.clone()
    };
    assert_eq!(total(OWN, ALL, ALL), own_island);

    let own_rows = IslandSnapshot {
        rows: own.rows.clone(),
        machines: Vec::new(),
        ..everything.clone()
    };
    assert_eq!(total(ALL, OWN, ALL), own_rows);

    let own_totals = IslandSnapshot {
        today_usd: own.today_usd,
        week_usd: own.week_usd,
        month_usd: own.month_usd,
        today_models: own.today_models.clone(),
        today_agents: own.today_agents.clone(),
        week_models: own.week_models.clone(),
        week_agents: own.week_agents.clone(),
        month_models: own.month_models.clone(),
        month_agents: own.month_agents.clone(),
        ..everything.clone()
    };
    assert_eq!(total(ALL, ALL, OWN), own_totals);

    let only_names_are_shared = IslandSnapshot {
        unpriced_models: everything.unpriced_models,
        models_seen: everything.models_seen,
        reported_models: everything.reported_models,
        ..own.clone()
    };
    assert_eq!(total(OWN, OWN, OWN), only_names_are_shared);
}

#[test]
fn an_idle_island_of_this_machine_ignores_a_running_other_one() {
    let own = IslandSnapshot {
        collapsed: idle(Some(1.0)),
        ..idle_snapshot()
    };
    let peer = IslandSnapshot {
        collapsed: running(&[Provider::Codex], 7.0, 2),
        ..idle_snapshot()
    };
    let counted = Counted {
        island: OWN,
        ..Counted::default()
    };
    let total = merged(machine("pc", &own), [machine("mac", &peer)], counted);
    assert_eq!(total.collapsed, idle(Some(1.0)));
}

#[test]
fn the_three_choices_are_read_from_their_own_switches() {
    let everything = Counted {
        island: ALL,
        rows: ALL,
        totals: ALL,
    };
    let cases = [
        (
            &MACHINES_IN_ISLAND,
            Counted {
                island: OWN,
                ..everything
            },
        ),
        (
            &MACHINES_IN_ROWS,
            Counted {
                rows: OWN,
                ..everything
            },
        ),
        (
            &MACHINES_IN_TOTALS,
            Counted {
                totals: OWN,
                ..everything
            },
        ),
    ];
    assert_eq!(Counted::chosen(&ChoiceSwitches::default()), everything);
    for (stored, expected) in cases {
        let choices = ChoiceSwitches::default();
        choices.set(stored, OWN);
        assert_eq!(Counted::chosen(&choices), expected, "{}", stored.key);
    }
}
