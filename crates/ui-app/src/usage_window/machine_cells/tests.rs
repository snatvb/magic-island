use super::*;
use crate::usage_window::machines::Machine;
use magic_island_settings::MachineIcon;

fn machines(count: usize) -> Vec<Machine> {
    (1..=count)
        .map(|place| Machine {
            name: format!("m{place}"),
            icon: MachineIcon::Server,
        })
        .collect()
}

fn cells_of(amounts: &[(f64, u64)], tokens: bool, is_unfolded: bool) -> MachineCells {
    let machines = machines(amounts.len());
    let shares = machines.iter().zip(amounts);
    let shares = shares.map(|(machine, (usd, processed_tokens))| MachineShare {
        machine,
        usd: *usd,
        processed_tokens: *processed_tokens,
    });
    machine_cells(shares.collect(), tokens, is_unfolded)
}

fn names(cells: &MachineCells) -> Vec<String> {
    let cells = cells.machines.iter().chain(&cells.rest);
    cells.map(|cell| cell.name.to_string()).collect()
}

#[test]
fn up_to_four_machines_are_all_shown_and_more_are_folded_into_one_cell() {
    for (count, folded) in [
        (2, vec!["m1", "m2"]),
        (4, vec!["m1", "m2", "m3", "m4"]),
        (5, vec!["m1", "m2", "m3", "2 more"]),
        (50, vec!["m1", "m2", "m3", "47 more"]),
    ] {
        let amounts = vec![(1.0, 1); count];
        let cells = cells_of(&amounts, false, false);
        assert_eq!(names(&cells), folded);
        assert!(!cells.can_be_folded);
        let unfolded = cells_of(&amounts, false, true);
        assert_eq!(unfolded.machines.len(), count);
        assert!(unfolded.rest.is_none());
        assert_eq!(unfolded.can_be_folded, count > 4, "{count}");
    }
}

#[test]
fn the_largest_machines_stand_first_by_money_or_by_tokens() {
    let amounts = [(1.0, 50), (5.0, 10), (3.0, 40), (3.0, 20), (4.0, 30)];
    assert_eq!(
        names(&cells_of(&amounts, false, true)),
        ["m2", "m5", "m3", "m4", "m1"]
    );
    assert_eq!(
        names(&cells_of(&amounts, true, true)),
        ["m1", "m3", "m5", "m4", "m2"]
    );
}

#[test]
fn the_last_cell_adds_up_the_machines_it_hides() {
    let amounts = [
        (50.0, 1_000),
        (30.0, 3_000),
        (10.0, 2_000),
        (6.0, 4_000),
        (4.0, 6_000),
    ];
    let texts = |tokens: bool| {
        let rest = cells_of(&amounts, tokens, false).rest.unwrap();
        [rest.name, rest.machine_icon, rest.amount, rest.secondary].map(String::from)
    };
    assert_eq!(
        texts(false),
        ["2 more", "", "$10.00", "10.0 % · 10k tokens"]
    );
    assert_eq!(texts(true), ["2 more", "", "3k", "18.8 % · $60.00"]);
}

#[test]
fn machines_that_spent_nothing_have_a_share_of_nothing() {
    let cells = cells_of(&[(0.0, 0); 5], false, false);
    let shares: Vec<_> = cells.machines.iter().chain(&cells.rest).collect();
    assert_eq!(shares.len(), 4);
    for cell in shares {
        assert!(cell.secondary.starts_with("0.0 %"), "{}", cell.secondary);
    }
}
