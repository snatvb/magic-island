use super::machines::{NOW, gone, row_on, seen, snapshot_of};
use super::*;
use magic_island_island::LimitShare;
use magic_island_settings::{MACHINES_LOOK, MachinesLook, SHARE_WINDOW, ShareWindow};

pub(super) fn working(row: SessionRow) -> SessionRow {
    SessionRow {
        running_since: Some(utc(NOW)),
        ..row
    }
}

pub(super) fn with_agents(row: SessionRow, count: usize) -> SessionRow {
    let agent = |index| row_on(row.machine.as_deref(), &format!("{}/agent-{index}", row.id));
    SessionRow {
        children: (0..count).map(agent).collect(),
        ..working(row)
    }
}

pub(super) fn priced(row: SessionRow, cost_usd: f64, tokens: u64) -> SessionRow {
    SessionRow {
        cost_usd,
        tokens,
        ..row
    }
}

pub(super) fn switches_with(look: MachinesLook) -> DisplaySwitches {
    let switches = DisplaySwitches::new(SpeedWindowSwitches::default());
    switches.speed.choices().set(&MACHINES_LOOK, look);
    switches
}

fn rows_after(flips: &[&str], look: MachinesLook, snapshot: &IslandSnapshot) -> Vec<RowView> {
    let switches = switches_with(look);
    for id in flips {
        switches.flip_fold(id);
    }
    switches.expanded(snapshot, utc(NOW)).rows
}

fn names(rows: &[RowView]) -> Vec<&str> {
    rows.iter().map(|row| row.name.as_str()).collect()
}

fn two_machines() -> IslandSnapshot {
    snapshot_of(
        vec![seen("pc", 1, 1.0), seen("mac", 0, 2.5)],
        vec![
            with_agents(row_on(None, "busy"), 1),
            row_on(None, "old 1"),
            row_on(None, "old 2"),
            row_on(Some("mac"), "mac/old 1"),
            row_on(Some("mac"), "mac/old 2"),
        ],
    )
}

#[test]
fn a_session_counts_its_agents_and_lists_every_one_only_when_opened() {
    let snapshot = snapshot_with_rows(vec![with_agents(row_on(None, "a"), 5)]);
    let agents = [
        "a/agent-0",
        "a/agent-1",
        "a/agent-2",
        "a/agent-3",
        "a/agent-4",
    ];
    let opened: Vec<&str> = std::iter::once("a").chain(agents).collect();
    for (flips, open, expected) in [
        (vec![], false, vec!["a"]),
        (vec!["a"], true, opened),
        (vec!["a", "a"], false, vec!["a"]),
    ] {
        let rows = rows_after(&flips, MachinesLook::Groups, &snapshot);
        assert_eq!(names(&rows), expected);
        assert_eq!((rows[0].agents.as_str(), rows[0].open), ("+5", open));
        assert!(rows[0].foldable);
        assert!(rows[1..].iter().all(|row| row.sub && !row.foldable));
    }
}

#[test]
fn a_session_without_agents_does_not_fold() {
    let snapshot = snapshot_with_rows(vec![working(row_on(None, "a"))]);
    let row = rows_after(&["a"], MachinesLook::Groups, &snapshot).remove(0);
    assert_eq!(
        (row.agents.as_str(), row.foldable, row.open),
        ("", false, false)
    );
}

#[test]
fn quiet_sessions_share_one_line_while_another_session_works() {
    let busy = || working(row_on(None, "busy"));
    let old = |id| row_on(None, id);
    for (rows, flips, expected) in [
        (
            vec![busy(), old("x"), old("y")],
            vec![],
            vec!["busy", "2 recent"],
        ),
        (
            vec![busy(), old("x"), old("y")],
            vec!["//recent/"],
            vec!["busy", "2 recent", "x", "y"],
        ),
        (vec![busy(), old("x")], vec![], vec!["busy", "x"]),
        (vec![old("x"), old("y")], vec![], vec!["x", "y"]),
        (vec![busy()], vec![], vec!["busy"]),
    ] {
        let shown = rows_after(&flips, MachinesLook::Groups, &snapshot_with_rows(rows));
        assert_eq!(names(&shown), expected);
    }
}

#[test]
fn the_line_of_quiet_sessions_sums_them_and_shows_tokens_under_the_cursor() {
    let snapshot = snapshot_with_rows(vec![
        priced(working(row_on(None, "busy")), 100.0, 9_000_000),
        priced(row_on(None, "x"), 1.25, 1_000_000),
        priced(row_on(None, "y"), 2.5, 500_000),
    ]);
    let switches = switches_with(MachinesLook::Groups);
    let cost = || switches.expanded(&snapshot, utc(NOW)).rows[1].cost.clone();
    assert_eq!(cost(), "$3.75");
    assert!(switches.note_row_hover("//recent/", true));
    assert_eq!(cost(), "1.5M");
}

#[test]
fn each_machine_folds_by_itself() {
    let snapshot = two_machines();
    for (flips, expected) in [
        (vec![], vec!["pc", "busy", "2 recent", "mac", "2 recent"]),
        (vec!["/pc"], vec!["pc", "mac", "2 recent"]),
        (
            vec!["//recent/mac"],
            vec![
                "pc",
                "busy",
                "2 recent",
                "mac",
                "2 recent",
                "mac/old 1",
                "mac/old 2",
            ],
        ),
        (vec!["/pc", "/mac"], vec!["pc", "mac"]),
    ] {
        let rows = rows_after(&flips, MachinesLook::Groups, &snapshot);
        assert_eq!(names(&rows), expected);
        let ids: BTreeSet<&str> = rows.iter().map(|row| row.id.as_str()).collect();
        assert_eq!(ids.len(), rows.len());
    }
}

#[test]
fn columns_are_there_for_everything_that_can_be_opened() {
    let speedy = |row| SessionRow {
        tokens_per_second: Some(50.0),
        ..row
    };
    let sharing = |row| SessionRow {
        limit_share: LimitShare {
            week: Some(9.2),
            five_hour: None,
        },
        ..row
    };
    let busy = || working(row_on(None, "busy"));
    let leading = |agent| SessionRow {
        children: vec![agent],
        ..busy()
    };
    for (rows, columns) in [
        (vec![busy()], (false, false)),
        (vec![leading(speedy(row_on(None, "agent")))], (true, false)),
        (vec![leading(sharing(row_on(None, "agent")))], (false, true)),
        (
            vec![busy(), sharing(row_on(None, "x")), row_on(None, "y")],
            (false, true),
        ),
        (
            vec![SessionRow {
                running_since: None,
                ..leading(speedy(row_on(None, "agent")))
            }],
            (false, false),
        ),
    ] {
        let mut snapshot = snapshot_with_rows(rows);
        for (machines, flip) in [(Vec::new(), ""), (vec![seen("pc", 1, 0.0)], "/pc")] {
            snapshot.machines = machines;
            let switches = switches_with(MachinesLook::Groups);
            switches.speed.set_shown(true);
            switches
                .speed
                .choices()
                .set(&SHARE_WINDOW, ShareWindow::Week);
            switches.flip_fold(flip);
            let view = switches.expanded(&snapshot, utc(NOW));
            assert_eq!((view.speed_column, view.share_column), columns);
        }
    }
}

#[test]
fn only_a_machine_with_sessions_folds() {
    let machines = vec![seen("pc", 1, 0.0), gone("mac", 60)];
    let snapshot = snapshot_of(machines, vec![working(row_on(None, "busy"))]);
    let headers: Vec<(bool, bool)> = rows_after(&[], MachinesLook::Groups, &snapshot)
        .iter()
        .filter(|row| row.header)
        .map(|row| (row.foldable, row.open))
        .collect();
    assert_eq!(headers, [(true, true), (false, true)]);
}

#[test]
fn with_icons_all_machines_share_one_line_of_quiet_sessions() {
    let rows = rows_after(&["busy"], MachinesLook::Icons, &two_machines());
    assert_eq!(names(&rows), ["busy", "busy/agent-0", "4 recent"]);
    let icons: Vec<bool> = rows
        .iter()
        .map(|row| !row.machine_icon.is_empty())
        .collect();
    assert_eq!(icons, [true, true, false]);
}

#[test]
fn a_session_of_a_machine_that_left_has_no_working_agents() {
    let stopped = SessionRow {
        running_since: None,
        ..with_agents(row_on(Some("mac"), "mac/a"), 3)
    };
    let machines = vec![seen("pc", 0, 1.0), gone("mac", 600)];
    let snapshot = snapshot_of(machines, vec![stopped]);
    for flips in [vec![], vec!["mac/a"]] {
        let rows = rows_after(&flips, MachinesLook::Groups, &snapshot);
        assert_eq!(names(&rows), ["pc", "mac", "mac/a"]);
        assert_eq!((rows[2].agents.as_str(), rows[2].foldable), ("", false));
    }
}
