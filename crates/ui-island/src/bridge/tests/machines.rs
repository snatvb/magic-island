use super::*;
use magic_island_island::SeenMachine;
use magic_island_settings::MachineIcon;

pub(super) const NOW: &str = "2026-12-23T12:00:00Z";
const HEADER_AND_ITS_SPACES_PX: f32 = 18.0 + 6.0 + 6.0;
const FIRST_HEADER_PX: f32 = 18.0 + 6.0;
const SECOND_HEADER_CENTRE_Y: f32 = 83.0;
const FIRST_HEADER_LINES: [usize; 2] = [44, 62];

pub(super) fn seen(name: &str, running: usize, today_usd: f64) -> SeenMachine {
    SeenMachine {
        name: name.to_string(),
        icon: MachineIcon::default(),
        running,
        today_usd,
        gone_at: None,
    }
}

pub(super) fn gone(name: &str, seconds_ago: i64) -> SeenMachine {
    SeenMachine {
        gone_at: Some(utc(NOW) - chrono::TimeDelta::seconds(seconds_ago)),
        ..seen(name, 0, 0.0)
    }
}

pub(super) fn row_on(machine: Option<&str>, id: &str) -> SessionRow {
    SessionRow {
        machine: machine.map(str::to_string),
        ..SessionRow::new(Provider::Claude, id)
    }
}

pub(super) fn snapshot_of(machines: Vec<SeenMachine>, rows: Vec<SessionRow>) -> IslandSnapshot {
    IslandSnapshot {
        machines,
        ..snapshot_with_rows(rows)
    }
}

fn view_of(snapshot: &IslandSnapshot) -> ExpandedView {
    expanded_view(
        snapshot,
        utc(NOW),
        ShareRings::Money,
        SharePeriod::Week,
        true,
    )
}

fn note_of(machine: SeenMachine) -> String {
    let machines = vec![seen("pc", 0, 0.0), machine];
    let rows = view_of(&snapshot_of(machines, Vec::new())).rows;
    rows[1].note.to_string()
}

#[test]
fn each_machine_heads_its_own_rows_and_their_subagents() {
    let mut busy = row_on(Some("mac"), "mac/busy");
    busy.running_since = Some(utc(NOW));
    busy.children = vec![row_on(Some("mac"), "mac/busy/agent")];
    let switches = DisplaySwitches::new(SpeedWindowSwitches::default());
    switches.flip_fold("mac/busy");
    let machines = vec![seen("pc", 0, 1.0), seen("mac", 2, 2.5), seen("nas", 0, 0.0)];
    let rows = vec![
        busy,
        row_on(None, "own first"),
        row_on(Some("mac"), "mac/old"),
        row_on(None, "own second"),
    ];
    let views = switches
        .expanded(&snapshot_of(machines, rows), utc(NOW))
        .rows;
    let shown: Vec<(&str, bool)> = views
        .iter()
        .map(|row| (row.name.as_str(), row.header))
        .collect();
    assert_eq!(
        shown,
        [
            ("pc", true),
            ("2 recent", false),
            ("mac", true),
            ("mac/busy", false),
            ("mac/busy/agent", false),
            ("mac/old", false),
            ("nas", true),
        ]
    );
    let sums = [&views[0].cost, &views[2].cost, &views[6].cost];
    assert_eq!(sums, ["$1.00", "$2.50", "$0.00"]);
}

#[test]
fn without_other_machines_there_are_no_headers() {
    let views = view_of(&snapshot_with_rows(vec![row_on(None, "own")])).rows;
    assert_eq!(views.len(), 1);
    assert!(!views[0].header);
}

#[test]
fn the_note_of_another_machine_tells_its_work_or_how_long_it_is_gone() {
    for (machine, note) in [
        (seen("mac", 4, 0.0), "4 running"),
        (seen("mac", 0, 0.0), "idle"),
        (gone("mac", -5), "offline"),
        (gone("mac", 59), "offline"),
        (gone("mac", 60), "offline 1 min"),
        (gone("mac", 12 * 60 + 59), "offline 12 min"),
        (gone("mac", 3_599), "offline 59 min"),
        (gone("mac", 3_600), "offline 1 h"),
        (gone("mac", 2 * 3_600 + 3_599), "offline 2 h"),
    ] {
        assert_eq!(note_of(machine), note);
    }
}

#[test]
fn this_machine_is_named_so_and_always_connected() {
    for (running, note) in [(2, "this machine · 2 running"), (0, "this machine · idle")] {
        let machines = vec![seen("pc", running, 0.0), gone("mac", 60)];
        let rows = view_of(&snapshot_of(machines, Vec::new())).rows;
        assert_eq!(rows[0].note, note);
        assert_eq!([rows[0].running, rows[1].running], [true, false]);
    }
}

#[test]
fn the_id_of_a_header_is_no_session_id() {
    let machines = vec![seen("pc", 0, 0.0), seen("mac", 0, 0.0)];
    let rows = vec![
        row_on(None, "pc"),
        row_on(None, "mac"),
        row_on(Some("mac"), "mac/mac"),
        row_on(Some("mac"), "mac/"),
    ];
    let views = view_of(&snapshot_of(machines, rows)).rows;
    let ids: BTreeSet<&str> = views.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids.len(), views.len());
}

#[test]
fn an_open_panel_with_a_gone_machine_needs_a_tick() {
    let connected = vec![seen("pc", 0, 0.0), seen("mac", 0, 0.0)];
    let left = vec![seen("pc", 0, 0.0), gone("mac", 60)];
    for (machines, side, needed) in [
        (left.clone(), Side::Expanded, true),
        (left, Side::Collapsed, false),
        (connected, Side::Expanded, false),
    ] {
        let snapshot = snapshot_of(machines, Vec::new());
        assert_eq!(needs_turn_tick(side, &snapshot), needed, "{side:?}");
    }
}

#[test]
fn headers_and_the_space_above_them_make_the_island_higher() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let rows = vec![row_on(None, "own"), row_on(Some("mac"), "mac/row")];
    let height_with = |machines: Vec<SeenMachine>| {
        let view = view_of(&snapshot_of(machines, rows.clone()));
        odometers.show_expanded(&island, &view);
        settle_island();
        island.get_expanded_height()
    };
    let flat = height_with(Vec::new());
    let grouped = height_with(vec![seen("pc", 0, 0.0), seen("mac", 0, 0.0)]);
    assert_eq!(grouped - flat, FIRST_HEADER_PX + HEADER_AND_ITS_SPACES_PX);
}

#[test]
fn a_header_drags_the_island_and_does_not_react_to_hover() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let machines = vec![seen("pc", 0, 0.0), seen("mac", 0, 0.0)];
    let rows = vec![row_on(Some("mac"), "mac/row")];
    odometers.show_expanded(&island, &view_of(&snapshot_of(machines, rows)));
    settle_island();
    let presses = Rc::new(Cell::new(0));
    let hovers = Rc::new(Cell::new(0));
    let (pressed, hovered) = (Rc::clone(&presses), Rc::clone(&hovers));
    island.on_drag_pressed(move || pressed.set(pressed.get() + 1));
    island.on_row_hover(move |_, _| hovered.set(hovered.get() + 1));
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    for (y, hovers_so_far) in [
        (SECOND_HEADER_CENTRE_Y, 0),
        (SECOND_HEADER_CENTRE_Y + 26.0, 1),
    ] {
        let position = slint::LogicalPosition::new(200.0, y);
        presses.set(0);
        window.dispatch_event(WindowEvent::PointerMoved { position });
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        slint::platform::update_timers_and_animations();
        assert_eq!((presses.get(), hovers.get()), (1, hovers_so_far), "{y}");
    }
}

#[test]
fn the_sum_of_a_machine_rolls_to_its_new_value() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let odometers = IslandOdometers::default();
    let show = |usd| {
        let machines = vec![seen("pc", 0, usd), seen("mac", 0, 0.0)];
        odometers.show_expanded(&island, &view_of(&snapshot_of(machines, Vec::new())));
    };
    let first_header = || {
        let mut buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        let lines = FIRST_HEADER_LINES.map(|line| line * ISLAND_W as usize);
        buffer.drain(lines[0]..lines[1]).collect::<Vec<_>>()
    };
    show(1.0);
    settle_island();
    let before = first_header();
    show(9.0);
    magic_island_ui_kit::test_platform::advance_time(MID_ROLL);
    let rolling = first_header();
    settle_island();
    let landed = first_header();
    assert!(before != rolling && rolling != landed);
}
