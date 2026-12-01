use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use agent_island_core::hover::PillRect;
use agent_island_core::settings::Settings;
use agent_island_win::{ctrl_pressed, cursor_position, monitor_at, move_window, window_origin};
use slint::ComponentHandle;

use crate::IslandWindow;
use crate::config::save_settings;
use crate::placement::{Placed, SNAP_MARGIN, place_at};
use crate::position::{dragged_origin, dropped, pill_screen_rect};

const SNAP_THRESHOLD: f64 = 32.0;

pub fn wire_drag(
    island: &IslandWindow,
    placed: Rc<Cell<Option<Placed>>>,
    settings: Rc<RefCell<Settings>>,
    save_to: Option<PathBuf>,
) {
    let dragging = Rc::new(Cell::new(None));

    let press_placed = placed.clone();
    let press_dragging = dragging.clone();
    island.on_drag_pressed(move || {
        if !ctrl_pressed() {
            return;
        }
        let Some(placed) = press_placed.get() else {
            return;
        };
        let Some(cursor) = cursor_position() else {
            return;
        };
        let Some(origin) = window_origin(placed.handle) else {
            return;
        };
        press_dragging.set(Some((cursor, origin)));
    });

    let moved_placed = placed.clone();
    let moved_dragging = dragging.clone();
    island.on_drag_moved(move || {
        let Some((start_cursor, start_origin)) = moved_dragging.get() else {
            return;
        };
        let Some(placed) = moved_placed.get() else {
            return;
        };
        let Some(cursor) = cursor_position() else {
            return;
        };
        let (x, y) = dragged_origin(start_cursor, start_origin, cursor);
        move_window(placed.handle, x, y);
    });

    let weak = island.as_weak();
    island.on_drag_released(move || {
        if dragging.take().is_none() {
            return;
        }
        let Some(on_screen) = placed.get() else {
            return;
        };
        let Some(island) = weak.upgrade() else {
            return;
        };
        let Some(origin) = window_origin(on_screen.handle) else {
            return;
        };
        let pill = pill_screen_rect(
            origin,
            PillRect {
                x: island.get_pill_x(),
                y: island.get_pill_y(),
                width: island.get_pill_width(),
                height: island.get_pill_height(),
            },
            on_screen.scale,
        );
        let center_x = (pill.left + pill.right).div_euclid(2);
        let center_y = (pill.top + pill.bottom).div_euclid(2);
        let Some(monitor) = monitor_at(center_x, center_y) else {
            return;
        };
        let margin = (SNAP_MARGIN * on_screen.scale).round() as i32;
        let threshold = (SNAP_THRESHOLD * on_screen.scale).round() as i32;
        let (spot, position) = dropped(pill, &monitor, margin, threshold);
        place_at(&island, &placed, spot, monitor.work_area);
        settings.borrow_mut().position = position;
        if let Some(path) = &save_to
            && let Err(error) = save_settings(path, &settings.borrow())
        {
            eprintln!("settings {}: {error}", path.display());
        }
    });
}
