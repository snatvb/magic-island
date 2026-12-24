use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use magic_island_motion::hover::CollapsedRect;
use magic_island_settings::Settings;
use magic_island_shared::screen::Spot;

use magic_island_ui_kit::platform::{
    cursor_position, drag_modifier_pressed, monitor_at, move_window, window_origin,
};
use slint::ComponentHandle;

use crate::IslandWindow;
use crate::drag_hint;
use crate::placement::{Placed, SNAP_MARGIN, place_at};
use crate::position::{dragged_origin, dropped, island_screen_rect};
use magic_island_store::save_position;

const SNAP_THRESHOLD: f64 = 32.0;

type Press = ((i32, i32), (i32, i32), Spot);

thread_local! {
    static PRESS: Cell<Option<Press>> = const { Cell::new(None) };
}

pub fn drag_in_progress() -> bool {
    PRESS.with(|press| press.get().is_some())
}

#[cfg(test)]
pub fn set_drag_in_progress(dragging: bool) {
    let spot = Spot {
        x: 0,
        y: 0,
        horizontal: magic_island_shared::screen::HorizontalAnchor::Center,
        vertical: magic_island_shared::screen::VerticalAnchor::Top,
    };
    PRESS.with(|press| press.set(dragging.then_some(((0, 0), (0, 0), spot))));
}

pub fn drag_accepted(ctrl: bool) -> bool {
    ctrl
}

pub fn moved_since_press(press: (i32, i32), release: (i32, i32)) -> bool {
    press != release
}

pub fn moved_spot(start: Spot, press_origin: (i32, i32), origin: (i32, i32)) -> Spot {
    Spot {
        x: start.x + (origin.0 - press_origin.0),
        y: start.y + (origin.1 - press_origin.1),
        horizontal: start.horizontal,
        vertical: start.vertical,
    }
}

pub fn wire_drag(
    island: &IslandWindow,
    placed: Rc<Cell<Option<Placed>>>,
    settings: Rc<RefCell<Settings>>,
    save_to: Option<PathBuf>,
) {
    let press_placed = placed.clone();
    island.on_drag_pressed(move || {
        if !drag_accepted(drag_modifier_pressed()) {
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
        PRESS.with(|press| press.set(Some((cursor, origin, placed.spot))));
    });

    let moved_placed = placed.clone();
    island.on_drag_moved(move || {
        let Some((start_cursor, start_origin, _)) = PRESS.with(Cell::get) else {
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
        let Some((press_cursor, press_origin, start_spot)) = PRESS.with(Cell::take) else {
            return;
        };
        let Some(release_cursor) = cursor_position() else {
            return;
        };
        if !moved_since_press(press_cursor, release_cursor) {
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
        let scale = island.window().scale_factor() as f64;
        let collapsed = island_screen_rect(
            origin,
            CollapsedRect {
                x: island.get_island_x(),
                y: island.get_island_y(),
                width: island.get_island_width(),
                height: island.get_island_height(),
            },
            scale,
        );
        let center_x = (collapsed.left + collapsed.right).div_euclid(2);
        let center_y = (collapsed.top + collapsed.bottom).div_euclid(2);
        let Some(monitor) = monitor_at(center_x, center_y) else {
            return;
        };
        let margin = (SNAP_MARGIN * scale).round() as i32;
        let threshold = (SNAP_THRESHOLD * scale).round() as i32;
        let moved = moved_spot(start_spot, press_origin, origin);
        let (spot, position) = dropped(collapsed, &monitor, margin, threshold, moved);
        place_at(&island, &placed, spot, monitor.work_area, scale);
        settings.borrow_mut().position = position.clone();
        if let Some(path) = &save_to
            && let Err(error) = save_position(path, &position)
        {
            log_line!("settings {}: {error}", path.display());
        }
        drag_hint::mark_seen(&island, &settings, save_to.as_deref());
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_shared::screen::{HorizontalAnchor, VerticalAnchor};

    use HorizontalAnchor::{Center, Left};
    use VerticalAnchor::Top;

    fn spot(x: i32, y: i32, horizontal: HorizontalAnchor, vertical: VerticalAnchor) -> Spot {
        Spot {
            x,
            y,
            horizontal,
            vertical,
        }
    }

    #[test]
    fn a_release_counts_as_a_drop_only_when_the_cursor_moved() {
        for (press, release, moved) in [
            ((700, 8), (700, 8), false),
            ((700, 8), (701, 8), true),
            ((700, 8), (700, 7), true),
        ] {
            assert_eq!(
                moved_since_press(press, release),
                moved,
                "press {press:?}, release {release:?}"
            );
        }
    }

    #[test]
    fn moved_spot_shifts_by_the_window_displacement() {
        assert_eq!(
            moved_spot(spot(917, 300, Center, Top), (700, 8), (650, 400)),
            spot(867, 692, Center, Top)
        );
    }

    #[test]
    fn moved_spot_shifts_on_a_negative_side_monitor() {
        assert_eq!(
            moved_spot(spot(-1873, 300, Left, Top), (-2000, 0), (-1990, -5)),
            spot(-1863, 295, Left, Top)
        );
    }
}
