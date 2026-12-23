use magic_island_domain::session::Provider;

use crate::{MAX_ROWS, SessionRow, listed};

fn rows_of(machine: Option<&str>, count: usize, dearest: f64) -> Vec<SessionRow> {
    (0..count)
        .map(|index| SessionRow {
            cost_usd: dearest - index as f64,
            running_since: Some("2026-12-23T10:00:00Z".parse().unwrap()),
            machine: machine.map(str::to_string),
            ..SessionRow::new(Provider::Claude, &format!("{index}"))
        })
        .collect()
}

#[test]
fn no_machine_is_squeezed_out_of_the_list() {
    for (counts, kept) in [
        ([3, 8, 0], [3, 5, 0]),
        ([6, 6, 0], [4, 4, 0]),
        ([8, 1, 0], [7, 1, 0]),
        ([20, 0, 0], [8, 0, 0]),
        ([0, 20, 0], [0, 8, 0]),
        ([1, 9, 9], [1, 5, 2]),
        ([9, 9, 9], [2, 4, 2]),
        ([2, 2, 2], [2, 2, 2]),
    ] {
        let machines = [(None, 10.0), (Some("mac"), 200.0), (Some("nas"), 100.0)];
        let rows = machines
            .iter()
            .zip(counts)
            .flat_map(|((machine, dearest), count)| rows_of(*machine, count, *dearest))
            .collect();
        let shown = listed(rows);
        let shown_of = machines.map(|(machine, _)| {
            let rows = shown.iter().filter(|row| row.machine.as_deref() == machine);
            rows.count()
        });
        assert_eq!(shown_of, kept, "{counts:?}");
        assert!(shown.len() <= MAX_ROWS);
        assert!(shown.is_sorted_by(|a, b| a.cost_usd >= b.cost_usd));
    }
}

#[test]
fn a_machine_keeps_its_first_rows() {
    let mut rows = rows_of(None, 6, 10.0);
    rows.reverse();
    rows.extend(rows_of(Some("mac"), 8, 200.0));
    let own_costs: Vec<f64> = listed(rows)
        .iter()
        .filter(|row| row.machine.is_none())
        .map(|row| row.cost_usd)
        .collect();
    assert_eq!(own_costs, [10.0, 9.0, 8.0, 7.0]);
}
