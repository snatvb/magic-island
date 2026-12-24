use super::folds::{priced, switches_with, with_agents, working};
use super::machines::{NOW, row_on, seen, snapshot_of};
use super::*;
use magic_island_island::LimitShare;
use magic_island_settings::{MachinesLook, SHARE_WINDOW, ShareWindow};
use std::sync::{Arc, Mutex};

const FIRST_ROW_CENTRE_Y: f32 = 55.0;
const ROW_STEP_PX: f32 = 28.0;
const AGENT_ROW_STEP_PX: f32 = 24.0;
const FIRST_ROW_BELOW_A_BOTTOM_ISLAND_TOP_PX: f32 = 25.0;

struct Panel {
    island: IslandWindow,
    odometers: Rc<IslandOdometers>,
    switches: DisplaySwitches,
    latest: Arc<Mutex<Option<IslandSnapshot>>>,
}

fn panel_of(snapshot: IslandSnapshot) -> Panel {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_loading(false);
    island.set_expansion(1.0);
    let panel = Panel {
        island,
        odometers: Rc::default(),
        switches: switches_with(MachinesLook::Groups),
        latest: Arc::default(),
    };
    HoverFlip {
        island: panel.island.as_weak(),
        latest: Arc::clone(&panel.latest),
        switches: panel.switches.clone(),
        odometers: Rc::clone(&panel.odometers),
        clock: Box::new(|| utc(NOW)),
    }
    .wire(&panel.island);
    panel.show(snapshot);
    panel
}

impl Panel {
    fn show(&self, snapshot: IslandSnapshot) {
        let view = self.switches.expanded(&snapshot, utc(NOW));
        *self.latest.lock().unwrap() = Some(snapshot);
        self.odometers.show_expanded(&self.island, &view);
        settle_island();
    }

    fn rows(&self) -> Vec<String> {
        let rows = self.island.get_rows();
        rows.iter().map(|row| row.name.to_string()).collect()
    }

    fn costs(&self) -> Vec<String> {
        let rows = self.island.get_rows();
        rows.iter().map(|row| row.cost.to_string()).collect()
    }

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

    fn press(&self, y: f32) {
        self.point_at(y);
        let position = slint::LogicalPosition::new(200.0, y);
        let button = slint::platform::PointerEventButton::Left;
        let window = self.island.window();
        window.dispatch_event(WindowEvent::PointerPressed { position, button });
    }

    fn release(&self, y: f32) {
        let position = slint::LogicalPosition::new(200.0, y);
        let button = slint::platform::PointerEventButton::Left;
        let window = self.island.window();
        window.dispatch_event(WindowEvent::PointerReleased { position, button });
        settle_island();
    }

    fn click(&self, y: f32) {
        self.press(y);
        self.release(y);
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
fn a_click_is_told_before_the_release_so_a_drag_is_still_known() {
    let island = crate::test_platform::island_in_bundled_font();
    island.set_expansion(1.0);
    let snapshot = snapshot_with_rows(vec![with_agents(row_on(None, "a"), 1)]);
    let view = switches_with(MachinesLook::Groups).expanded(&snapshot, utc(NOW));
    show_expanded(&island, &view);
    settle_island();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let (folded, released) = (Rc::clone(&calls), Rc::clone(&calls));
    island.on_row_fold(move |id| folded.borrow_mut().push(id.to_string()));
    island.on_drag_released(move || released.borrow_mut().push("released".to_string()));
    let position = slint::LogicalPosition::new(200.0, FIRST_ROW_CENTRE_Y);
    let button = slint::platform::PointerEventButton::Left;
    let window = island.window();
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(*calls.borrow(), ["a", "released"]);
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
    assert_eq!(panel.rows(), ["a", "b"]);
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
    assert_eq!(panel.island.get_expanded_height(), opened);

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
    panel.show(snapshot_with_rows(vec![with_agents(row_on(None, "b"), 1)]));
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.rows(), ["b", "b/agent-0"]);
}

#[test]
fn a_list_with_rows_below_its_edge_fades_out_until_they_are_reached() {
    let rows = vec![with_agents(row_on(None, "a"), 9)];
    let panel = panel_of(snapshot_with_rows(rows));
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
    let machines = vec![seen("pc", 1, 0.0), seen("mac", 0, 0.0)];
    let panel = panel_of(snapshot_of(machines, vec![working(row_on(None, "busy"))]));
    let open = panel.island.get_expanded_height();
    panel.click(FIRST_ROW_CENTRE_Y);
    assert_eq!(open - panel.island.get_expanded_height(), ROW_STEP_PX);
}

#[test]
fn at_the_bottom_of_the_screen_a_closed_row_stays_under_the_cursor() {
    let panel = panel_of(snapshot_with_rows(vec![with_agents(row_on(None, "a"), 6)]));
    panel.island.set_v_align(1.0);
    settle_island();
    let closed = panel.island.get_expanded_height();
    let first_row = || panel.island.get_island_y() + FIRST_ROW_BELOW_A_BOTTOM_ISLAND_TOP_PX;
    panel.click(first_row());
    let at = first_row();
    for rows in [1, 7, 1] {
        panel.click(at);
        assert_eq!((panel.rows().len(), first_row()), (rows, at));
    }
    panel.island.set_expansion(0.0);
    settle_island();
    panel.island.set_expansion(1.0);
    settle_island();
    assert_eq!(panel.island.get_expanded_height(), closed);
}

#[test]
fn a_row_that_took_the_place_of_the_pressed_one_does_not_open() {
    let [a, b] = ["a", "b"].map(|id| with_agents(row_on(None, id), 1));
    let panel = panel_of(snapshot_with_rows(vec![a.clone(), b.clone()]));
    panel.press(FIRST_ROW_CENTRE_Y);
    panel.show(snapshot_with_rows(vec![b, a]));
    panel.release(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.rows(), ["b", "a"]);
}

#[test]
fn a_row_that_left_from_under_the_cursor_takes_the_hand_with_it() {
    let both = || {
        let b = with_agents(row_on(None, "b"), 1);
        snapshot_with_rows(vec![working(row_on(None, "a")), b])
    };
    let panel = panel_of(both());
    panel.point_at(FIRST_ROW_CENTRE_Y + ROW_STEP_PX);
    assert!(panel.island.get_wants_pointer());
    panel.show(snapshot_with_rows(vec![working(row_on(None, "a"))]));
    panel.point_at(10.0);
    panel.show(both());
    assert!(!panel.island.get_wants_pointer());
}

#[test]
fn tokens_follow_the_cursor_when_a_snapshot_swaps_the_row_under_it() {
    let [a, b] = ["a", "b"].map(|id| priced(working(row_on(None, id)), 1.0, 2_000_000));
    let panel = panel_of(snapshot_with_rows(vec![a.clone(), b.clone()]));
    panel.point_at(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.costs(), ["2.0M", "$1.00"]);
    panel.show(snapshot_with_rows(vec![b.clone(), a.clone()]));
    assert_eq!(panel.costs(), ["2.0M", "$1.00"]);
    panel.show(snapshot_with_rows(vec![b]));
    let window = panel.island.window();
    window.dispatch_event(WindowEvent::PointerExited);
    settle_island();
    assert_eq!(panel.costs(), ["$1.00"]);
}

#[test]
fn a_session_that_left_from_under_the_cursor_comes_back_with_its_price() {
    let [a, b] = ["a", "b"].map(|id| priced(working(row_on(None, id)), 1.0, 2_000_000));
    let machines = || vec![seen("pc", 1, 5.0), seen("mac", 0, 0.0)];
    let both = snapshot_with_rows(vec![a.clone(), b.clone()]);
    for without_b in [
        snapshot_with_rows(vec![a.clone()]),
        snapshot_of(machines(), vec![a.clone()]),
    ] {
        let panel = panel_of(both.clone());
        let second_row = FIRST_ROW_CENTRE_Y + ROW_STEP_PX;
        panel.point_at(second_row);
        assert_eq!(panel.costs(), ["$1.00", "2.0M"]);
        panel.show(without_b);
        panel
            .island
            .window()
            .dispatch_event(WindowEvent::PointerExited);
        settle_island();
        panel.show(both.clone());
        assert_eq!(panel.costs(), ["$1.00", "$1.00"]);
    }
}

#[test]
fn a_session_replaced_by_a_machine_header_does_not_keep_its_tokens() {
    let a = priced(working(row_on(None, "a")), 1.0, 2_000_000);
    let panel = panel_of(snapshot_with_rows(vec![a.clone()]));
    panel.point_at(FIRST_ROW_CENTRE_Y);
    assert_eq!(panel.costs(), ["2.0M"]);
    panel.show(snapshot_of(vec![seen("pc", 1, 5.0)], vec![a]));
    assert_eq!(panel.costs(), ["$5.00", "$1.00"]);
}

#[test]
fn at_the_bottom_the_held_height_leaves_smoothly_with_the_closing_panel() {
    let panel = panel_of(snapshot_with_rows(vec![with_agents(row_on(None, "a"), 6)]));
    panel.island.set_v_align(1.0);
    settle_island();
    let first_row = || panel.island.get_island_y() + FIRST_ROW_BELOW_A_BOTTOM_ISLAND_TOP_PX;
    panel.click(first_row());
    panel.click(first_row());
    let heights: Vec<f32> = (0..=100)
        .rev()
        .map(|percent| {
            panel.island.set_expansion(percent as f32 / 100.0);
            slint::platform::update_timers_and_animations();
            panel.island.get_island_height()
        })
        .collect();
    let steps: Vec<f32> = heights.windows(2).map(|pair| pair[0] - pair[1]).collect();
    let widest = steps.iter().copied().fold(0.0, f32::max);
    assert!(widest < 2.0 * steps[0], "{widest} against {}", steps[0]);
}

#[test]
fn opening_a_line_keeps_the_width_of_the_panel() {
    let shared = SessionRow {
        limit_share: LimitShare {
            week: Some(9.2),
            five_hour: Some(41.0),
        },
        ..row_on(None, "x")
    };
    let rows = vec![working(row_on(None, "a")), shared, row_on(None, "y")];
    let snapshot = snapshot_with_rows(rows);
    let panel = panel_of(snapshot.clone());
    let without_shares = panel.island.get_expanded_width();
    let choices = panel.switches.speed.choices();
    choices.set(&SHARE_WINDOW, ShareWindow::Week);
    panel.show(snapshot);
    let closed = panel.island.get_expanded_width();
    assert!(closed > without_shares);
    panel.click(FIRST_ROW_CENTRE_Y + ROW_STEP_PX);
    assert_eq!(panel.rows().len(), 4);
    assert_eq!(panel.island.get_expanded_width(), closed);
}

#[test]
fn the_chip_draws_the_number_of_agents() {
    let row_with = |agents| {
        let panel = panel_of(snapshot_with_rows(vec![with_agents(
            row_on(None, "a"),
            agents,
        )]));
        let buffer =
            magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
        drop(panel);
        let line = |y: usize| y * ISLAND_W as usize;
        buffer[line(44)..line(66)].to_vec()
    };
    let chip_pixels = |row: &[slint::Rgb8Pixel]| {
        let fill = |pixel: &&slint::Rgb8Pixel| (pixel.r, pixel.g, pixel.b) == (0x2c, 0x2c, 0x2e);
        row.iter().filter(fill).count()
    };
    let [none, one, dozen] = [0, 1, 12].map(row_with);
    assert!(chip_pixels(&none) < 10);
    assert!(chip_pixels(&one) > 100);
    assert!(chip_pixels(&dozen) > chip_pixels(&one));
}
