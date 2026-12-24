use super::machines::{NOW, gone, row_on, seen, snapshot_of};
use super::*;
use magic_island_island::SeenMachine;
use magic_island_settings::{MACHINES_LOOK, MachineIcon, MachinesLook};
use slint::Rgb8Pixel;

const SPACE_ABOVE_THE_LINE_PX: f32 = 12.0;
const LINE_PX: f32 = 15.0;
const PANEL_PADDING_PX: usize = 14;
const FIRST_ROW_Y: usize = 44;
const ROW_PX: usize = 22;
const SUB_ROW_Y: usize = FIRST_ROW_Y + ROW_PX + 6;
const SUB_ROW_PX: usize = 18;
const ICON_PX: usize = 12;
const SIDE_BEARING_PX: usize = 2;
const ICON_AND_SHORT_NAME_PX: usize = 40;
const ICON_IS_WIDER_THAN_A_DOT_BY: usize = 6;
const USUAL_WIDTH_PX: f32 = 420.0;

fn with_icon(icon: MachineIcon, machine: SeenMachine) -> SeenMachine {
    SeenMachine { icon, ..machine }
}

fn running_row(machine: Option<&str>, id: &str) -> SessionRow {
    SessionRow {
        running_since: Some(utc(NOW)),
        ..row_on(machine, id)
    }
}

fn three_machines() -> IslandSnapshot {
    let machines = vec![
        with_icon(MachineIcon::Briefcase, seen("pc", 0, 1.0)),
        with_icon(MachineIcon::Laptop, seen("mac", 1, 2.5)),
        with_icon(MachineIcon::Server, gone("nas", 12 * 60)),
    ];
    let mut busy = running_row(Some("mac"), "mac/busy");
    busy.children = vec![running_row(Some("mac"), "mac/busy/agent")];
    let rows = vec![
        busy,
        row_on(None, "own"),
        row_on(Some("nas"), "nas/old"),
        row_on(Some("mac"), "mac/old"),
    ];
    snapshot_of(machines, rows)
}

fn switches_with(look: MachinesLook) -> DisplaySwitches {
    let switches = DisplaySwitches::new(SpeedWindowSwitches::default());
    switches.speed.choices().set(&MACHINES_LOOK, look);
    switches.flip_fold("mac/busy");
    switches.flip_fold("//recent/");
    switches
}

fn view_in(look: MachinesLook, snapshot: &IslandSnapshot) -> ExpandedView {
    switches_with(look).expanded(snapshot, utc(NOW))
}

fn names_and_icons(view: &ExpandedView) -> Vec<(&str, &str)> {
    view.rows
        .iter()
        .map(|row| (row.name.as_str(), row.machine_icon.as_str()))
        .collect()
}

fn drawn(view: &ExpandedView) -> (IslandWindow, Vec<Rgb8Pixel>) {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    show_expanded(&island, view);
    settle_island();
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    (island, buffer)
}

fn is_ink(pixel: Rgb8Pixel) -> bool {
    pixel.r.max(pixel.g).max(pixel.b) > 60
}

fn ink_columns(
    buffer: &[Rgb8Pixel],
    top: usize,
    height: usize,
    columns: std::ops::Range<usize>,
) -> Vec<usize> {
    columns
        .filter(|x| (top..top + height).any(|y| is_ink(buffer[y * ISLAND_W as usize + x])))
        .collect()
}

#[test]
fn with_icons_the_rows_keep_their_order_and_carry_the_icon_of_their_machine() {
    let view = view_in(MachinesLook::Icons, &three_machines());
    let expected = [
        ("mac/busy", "laptop"),
        ("mac/busy/agent", "laptop"),
        ("3 recent", ""),
        ("own", "briefcase"),
        ("nas/old", "server"),
        ("mac/old", "laptop"),
    ];
    assert_eq!(names_and_icons(&view), expected);
    assert!(view.rows.iter().all(|row| !row.header));
}

#[test]
fn the_line_under_the_rows_names_every_machine_with_its_sum_or_its_absence() {
    let view = view_in(MachinesLook::Icons, &three_machines());
    let mark = |icon: &str, name: &str, amount: &str, gone| MachineMark {
        icon: icon.into(),
        name: name.into(),
        amount: amount.into(),
        gone,
    };
    let expected = [
        mark("briefcase", "pc", "$1.00", false),
        mark("laptop", "mac", "$2.50", false),
        mark("server", "nas", "offline 12 min", true),
    ];
    assert_eq!(view.machines, expected);
}

#[test]
fn with_groups_only_the_headers_carry_the_icons() {
    let view = view_in(MachinesLook::Groups, &three_machines());
    let expected = [
        ("pc", "briefcase"),
        ("own", ""),
        ("mac", "laptop"),
        ("mac/busy", ""),
        ("mac/busy/agent", ""),
        ("mac/old", ""),
        ("nas", "server"),
        ("nas/old", ""),
    ];
    assert_eq!(names_and_icons(&view), expected);
    assert_eq!(view.machines, []);
}

#[test]
fn without_other_machines_both_looks_are_the_same() {
    let snapshot = snapshot_of(Vec::new(), vec![running_row(None, "own")]);
    let icons = view_in(MachinesLook::Icons, &snapshot);
    assert_eq!(names_and_icons(&icons), [("own", "")]);
    assert_eq!(icons, view_in(MachinesLook::Groups, &snapshot));
}

#[test]
fn a_hovered_row_shows_tokens_with_icons_too() {
    let mut snapshot = three_machines();
    snapshot.rows[1].tokens = 1_234_567;
    let switches = switches_with(MachinesLook::Icons);
    assert!(switches.note_row_hover("own", true));
    let view = switches.expanded(&snapshot, utc(NOW));
    assert_eq!(view.rows[3].cost, "1.2M");
}

#[test]
fn the_line_makes_the_island_higher_by_itself_and_the_space_above_it() {
    let mut snapshot = three_machines();
    let height_of = |snapshot: &IslandSnapshot| {
        let (island, _) = drawn(&view_in(MachinesLook::Icons, snapshot));
        island.get_expanded_height()
    };
    let with_line = height_of(&snapshot);
    snapshot.machines.clear();
    let without = height_of(&snapshot);
    assert_eq!(with_line - without, SPACE_ABOVE_THE_LINE_PX + LINE_PX);
}

#[test]
fn a_running_session_has_a_green_icon_and_a_finished_one_a_grey_one() {
    let mut snapshot = three_machines();
    snapshot.rows = vec![
        running_row(Some("mac"), "mac/a"),
        row_on(Some("mac"), "mac/b"),
    ];
    let (island, buffer) = drawn(&view_in(MachinesLook::Icons, &snapshot));
    let left = island.get_island_x() as usize + PANEL_PADDING_PX;
    let brightest = |top: usize| {
        (top..top + ROW_PX)
            .flat_map(|y| (left..left + ICON_PX).map(move |x| y * ISLAND_W as usize + x))
            .map(|at| buffer[at])
            .max_by_key(|pixel| pixel.g)
            .unwrap()
    };
    let running = brightest(FIRST_ROW_Y);
    let finished = brightest(FIRST_ROW_Y + ROW_PX + 6);
    assert!(running.g > 100 && running.g > 2 * running.r, "{running:?}");
    assert!(finished.g > 60 && finished.g == finished.r, "{finished:?}");
}

#[test]
fn a_subagent_moves_right_with_the_icon_of_its_session() {
    let mut snapshot = three_machines();
    snapshot.rows.truncate(1);
    let left_edge = |snapshot: &IslandSnapshot| {
        let (island, buffer) = drawn(&view_in(MachinesLook::Icons, snapshot));
        let left = island.get_island_x() as usize;
        let columns = ink_columns(&buffer, SUB_ROW_Y, SUB_ROW_PX, left..left + 100);
        columns[0] - left
    };
    let after_an_icon = left_edge(&snapshot);
    snapshot.machines.clear();
    let after_a_dot = left_edge(&snapshot);
    assert_eq!(after_an_icon - after_a_dot, ICON_IS_WIDER_THAN_A_DOT_BY);
}

#[test]
fn the_line_of_many_machines_with_long_names_stays_inside_the_panel() {
    let long = "a-machine-with-a-very-long-name";
    let machines_of = |count: usize| {
        let others = (1..count).map(|index| SeenMachine {
            gone_at: (index == 1).then(|| utc(NOW) - chrono::TimeDelta::minutes(12)),
            ..seen(&format!("{index}-{long}"), 0, 123.45)
        });
        std::iter::once(seen(long, 0, 123.45))
            .chain(others)
            .collect()
    };
    for (count, is_wider) in [(2, false), (3, false), (5, true)] {
        let snapshot = snapshot_of(machines_of(count), Vec::new());
        let (island, buffer) = drawn(&view_in(MachinesLook::Icons, &snapshot));
        let width = island.get_expanded_width();
        assert_eq!(width > USUAL_WIDTH_PX, is_wider, "{count}: {width}");
        let left = island.get_island_x() as usize;
        let right = left + width as usize;
        let top = (island.get_collapsed_height() + 1.0) as usize + 6 + 16 + 12;
        let inked = ink_columns(&buffer, top, LINE_PX as usize, 0..ISLAND_W as usize);
        let from_the_edge = inked[0] - (left + PANEL_PADDING_PX);
        assert!(from_the_edge <= SIDE_BEARING_PX, "{count}: {from_the_edge}");
        let last = right - PANEL_PADDING_PX - 1;
        let to_the_edge = last - inked[inked.len() - 1];
        assert!(to_the_edge <= SIDE_BEARING_PX, "{count}: {to_the_edge}");
    }
}

#[test]
fn a_long_name_in_the_line_does_not_shorten_the_short_ones() {
    let long = "a-machine-with-a-very-long-name";
    let first_entry_of = |names: [&str; 3]| {
        let machines = names.map(|name| seen(name, 0, 12_345.67)).to_vec();
        let snapshot = snapshot_of(machines, Vec::new());
        let (island, buffer) = drawn(&view_in(MachinesLook::Icons, &snapshot));
        assert_eq!(island.get_expanded_width(), USUAL_WIDTH_PX);
        let left = island.get_island_x() as usize + PANEL_PADDING_PX;
        let top = (island.get_collapsed_height() + 1.0) as usize + 6 + 16 + 12;
        let lines = top..top + LINE_PX as usize;
        lines
            .flat_map(|y| (left..left + ICON_AND_SHORT_NAME_PX).map(move |x| (x, y)))
            .map(|(x, y)| buffer[y * ISLAND_W as usize + x])
            .collect::<Vec<_>>()
    };
    for short in ["pc", "mac"] {
        let beside_short_ones = first_entry_of([short, "nas", "pi"]);
        assert!(
            first_entry_of([short, long, "nas"]) == beside_short_ones,
            "{short}"
        );
        assert!(
            first_entry_of([long, short, "nas"]) != beside_short_ones,
            "{short}"
        );
    }
}
