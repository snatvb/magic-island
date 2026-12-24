use super::machines::{NOW, gone, row_on, seen, snapshot_of};
use super::*;
use magic_island_island::SeenMachine;
use magic_island_settings::{MACHINES_LOOK, MachinesLook};

const FIRST_ROW_CENTRE_Y: f32 = 55.0;
const ROW_STEP_PX: f32 = 28.0;
const AGENT_ROW_STEP_PX: f32 = 24.0;

fn working(row: SessionRow) -> SessionRow {
    SessionRow {
        running_since: Some(utc(NOW)),
        ..row
    }
}

fn with_agents(row: SessionRow, count: usize) -> SessionRow {
    let agent = |index| row_on(row.machine.as_deref(), &format!("{}/agent-{index}", row.id));
    SessionRow {
        children: (0..count).map(agent).collect(),
        ..working(row)
    }
}

fn priced(row: SessionRow, cost_usd: f64, tokens: u64) -> SessionRow {
    SessionRow {
        cost_usd,
        tokens,
        ..row
    }
}

fn switches_with(look: MachinesLook) -> DisplaySwitches {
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

struct Panel {
    island: IslandWindow,
    odometers: Rc<IslandOdometers>,
    folded: Rc<RefCell<Vec<String>>>,
}

fn panel_of(snapshot: IslandSnapshot) -> Panel {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = Rc::new(IslandOdometers::default());
    let switches = switches_with(MachinesLook::Groups);
    odometers.show_expanded(&island, &switches.expanded(&snapshot, utc(NOW)));
    let flip = HoverFlip {
        island: island.as_weak(),
        latest: std::sync::Arc::new(std::sync::Mutex::new(Some(snapshot))),
        switches,
        odometers: Rc::clone(&odometers),
        clock: Box::new(|| utc(NOW)),
    };
    let folded = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&folded);
    island.on_row_fold(move |id| {
        log.borrow_mut().push(id.to_string());
        flip.row_folded(&id);
    });
    let log = Rc::clone(&folded);
    island.on_drag_released(move || log.borrow_mut().push("released".to_string()));
    settle_island();
    Panel {
        island,
        odometers,
        folded,
    }
}

impl Panel {
    fn scroll(&self, delta_y: f32) {
        let position = slint::LogicalPosition::new(200.0, FIRST_ROW_CENTRE_Y);
        let delta_x = 0.0;
        self.island
            .window()
            .dispatch_event(WindowEvent::PointerScrolled {
                position,
                delta_x,
                delta_y,
            });
        settle_island();
    }

    fn point_at(&self, y: f32) {
        let position = slint::LogicalPosition::new(200.0, y);
        let window = self.island.window();
        window.dispatch_event(WindowEvent::PointerMoved { position });
        slint::platform::update_timers_and_animations();
    }

    fn click(&self, y: f32) {
        self.point_at(y);
        let position = slint::LogicalPosition::new(200.0, y);
        let button = slint::platform::PointerEventButton::Left;
        let window = self.island.window();
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        settle_island();
    }
}

#[test]
fn a_click_opens_a_session_and_the_next_one_closes_it() {
    let rows = vec![
        with_agents(row_on(None, "a"), 2),
        working(row_on(None, "b")),
    ];
    let panel = panel_of(snapshot_with_rows(rows));
    let closed = panel.island.get_expanded_height();
    panel.click(FIRST_ROW_CENTRE_Y);
    let opened = panel.island.get_expanded_height();
    assert_eq!(opened - closed, 2.0 * AGENT_ROW_STEP_PX);
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.island.get_expanded_height(), closed);
}

#[test]
fn a_fold_is_told_before_the_release_so_a_drag_is_still_known() {
    let panel = panel_of(snapshot_with_rows(vec![with_agents(row_on(None, "a"), 1)]));
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(*panel.folded.borrow(), ["a", "released"]);
}

#[test]
fn a_drag_that_ends_on_a_row_does_not_open_it() {
    let panel = panel_of(snapshot_with_rows(vec![with_agents(row_on(None, "a"), 2)]));
    let closed = panel.island.get_expanded_height();
    crate::drag::set_drag_in_progress(true);
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.island.get_expanded_height(), closed);
    crate::drag::set_drag_in_progress(false);
    panel.click(FIRST_ROW_CENTRE_Y);
    assert!(panel.island.get_expanded_height() > closed);
}

#[test]
fn only_a_row_that_folds_takes_a_click_and_the_hand_cursor() {
    let rows = vec![
        with_agents(row_on(None, "a"), 1),
        working(row_on(None, "b")),
    ];
    let panel = panel_of(snapshot_with_rows(rows));
    panel.point_at(FIRST_ROW_CENTRE_Y);
    assert!(panel.island.get_wants_pointer());
    panel.click(FIRST_ROW_CENTRE_Y + ROW_STEP_PX);
    assert!(!panel.island.get_wants_pointer());
    assert_eq!(*panel.folded.borrow(), ["released"]);
}

#[test]
fn rows_that_do_not_fit_are_reached_by_the_wheel_and_a_closed_list_is_whole_again() {
    const ROOM_PX: f32 = 100.0;
    let rows = vec![
        with_agents(row_on(None, "a"), 9),
        working(row_on(None, "b")),
    ];
    let panel = panel_of(snapshot_with_rows(rows));
    let closed = panel.island.get_expanded_height();
    let closed_rows = ROW_STEP_PX * 2.0 - 6.0;
    panel.island.set_rows_room(ROOM_PX);
    settle_island();
    assert_eq!(panel.island.get_expanded_height(), closed);
    panel.click(FIRST_ROW_CENTRE_Y);
    let opened = panel.island.get_expanded_height();
    assert_eq!(opened - closed, ROOM_PX - closed_rows);

    panel.scroll(-1_000.0);
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(*panel.folded.borrow(), ["a", "released", "released"]);

    panel.scroll(1_000.0);
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.island.get_expanded_height(), closed);
}

#[test]
fn a_scrolled_list_that_got_shorter_starts_from_its_first_row_again() {
    let long = vec![with_agents(row_on(None, "a"), 9)];
    let panel = panel_of(snapshot_with_rows(long));
    panel.island.set_rows_room(100.0);
    panel.click(FIRST_ROW_CENTRE_Y);
    panel.scroll(-1_000.0);
    let short = snapshot_with_rows(vec![with_agents(row_on(None, "b"), 1)]);
    let view = switches_with(MachinesLook::Groups).expanded(&short, utc(NOW));
    panel.odometers.show_expanded(&panel.island, &view);
    settle_island();
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(
        panel.folded.borrow().last_chunk(),
        Some(&["b", "released"].map(str::to_string))
    );
}

#[test]
fn a_list_with_rows_below_its_edge_fades_out_until_they_are_reached() {
    let rows = vec![with_agents(row_on(None, "a"), 9)];
    let panel = panel_of(snapshot_with_rows(rows));
    panel.island.set_loading(false);
    panel.island.set_rows_room(98.0);
    panel.click(FIRST_ROW_CENTRE_Y);
    let brightest_of_last_row = || {
        let buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let bottom = 44 + 98;
        let row = &buffer[(bottom - 12) * ISLAND_W as usize..bottom * ISLAND_W as usize];
        row.iter().map(|pixel| pixel.g).max().unwrap()
    };
    let faded = brightest_of_last_row();
    panel.scroll(-1_000.0);
    let whole = brightest_of_last_row();
    assert!(
        2 * u32::from(faded) < u32::from(whole),
        "{faded} against {whole}"
    );
}

#[test]
fn a_machine_header_folds_on_a_click() {
    let machines: Vec<SeenMachine> = vec![seen("pc", 1, 0.0), seen("mac", 0, 0.0)];
    let panel = panel_of(snapshot_of(machines, vec![working(row_on(None, "busy"))]));
    let open = panel.island.get_expanded_height();
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(open - panel.island.get_expanded_height(), ROW_STEP_PX);
}
