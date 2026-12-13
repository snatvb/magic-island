use slint::platform::WindowEvent;
use slint::{ComponentHandle, LogicalPosition};

use crate::IslandWindow;

pub trait PointerTarget {
    fn dispatch(&self, event: WindowEvent);
    fn wants_pointer(&self) -> bool;
}

impl PointerTarget for IslandWindow {
    fn dispatch(&self, event: WindowEvent) {
        self.window().dispatch_event(event);
    }

    fn wants_pointer(&self) -> bool {
        self.get_wants_pointer()
    }
}

pub fn window_local(window_origin: (i32, i32), scale: f64, cursor: (i32, i32)) -> LogicalPosition {
    let x = f64::from(cursor.0 - window_origin.0) / scale;
    let y = f64::from(cursor.1 - window_origin.1) / scale;
    LogicalPosition::new(x as f32, y as f32)
}

#[derive(Default)]
pub struct PointerFeed {
    last: Option<LogicalPosition>,
    pointing: bool,
}

impl PointerFeed {
    pub fn pointing(&self) -> bool {
        self.pointing
    }

    pub fn feed(
        &mut self,
        target: &impl PointerTarget,
        position: Option<LogicalPosition>,
    ) -> Option<bool> {
        if position == self.last {
            return None;
        }
        self.last = position;
        let event = match position {
            Some(position) => WindowEvent::PointerMoved { position },
            None => WindowEvent::PointerExited,
        };
        target.dispatch(event);
        let pointing = target.wants_pointer();
        if pointing == self.pointing {
            return None;
        }
        self.pointing = pointing;
        Some(pointing)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct RecordingTarget {
        events: RefCell<Vec<WindowEvent>>,
    }

    impl PointerTarget for RecordingTarget {
        fn dispatch(&self, event: WindowEvent) {
            self.events.borrow_mut().push(event);
        }

        fn wants_pointer(&self) -> bool {
            false
        }
    }

    #[test]
    fn a_position_is_dispatched_once_until_it_changes() {
        let target = RecordingTarget::default();
        let mut feed = PointerFeed::default();
        let at = LogicalPosition::new(10.0, 12.0);

        feed.feed(&target, Some(at));
        feed.feed(&target, Some(at));

        assert_eq!(
            *target.events.borrow(),
            vec![WindowEvent::PointerMoved { position: at }]
        );
    }

    #[test]
    fn leaving_the_island_dispatches_an_exit_not_a_move() {
        let target = RecordingTarget::default();
        let mut feed = PointerFeed::default();
        let at = LogicalPosition::new(10.0, 12.0);

        feed.feed(&target, Some(at));
        feed.feed(&target, None);

        assert_eq!(
            *target.events.borrow(),
            vec![
                WindowEvent::PointerMoved { position: at },
                WindowEvent::PointerExited,
            ]
        );
    }

    #[test]
    fn window_local_turns_screen_pixels_into_window_logical_points() {
        let cases = [
            ((100, 8), 1.0, (123, 8), (23.0, 0.0)),
            ((100, 8), 2.0, (146, 44), (23.0, 18.0)),
            ((-1920, 0), 1.5, (-1890, 30), (20.0, 20.0)),
            ((100, 8), 2.0, (90, 4), (-5.0, -2.0)),
        ];
        for (origin, scale, cursor, (x, y)) in cases {
            assert_eq!(
                window_local(origin, scale, cursor),
                LogicalPosition::new(x, y),
                "origin {origin:?}, scale {scale}, cursor {cursor:?}"
            );
        }
    }

    fn expanded_island() -> IslandWindow {
        magic_island_ui_kit::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_expansion(1.0);
        magic_island_ui_kit::test_platform::render_last_window(640, 400);
        island
    }

    fn refresh_link_centre(island: &IslandWindow) -> LogicalPosition {
        LogicalPosition::new(
            island.get_refresh_link_x() + island.get_refresh_link_width() / 2.0,
            island.get_refresh_link_y() + island.get_refresh_link_height() / 2.0,
        )
    }

    #[test]
    fn the_pointer_over_the_refresh_link_wants_the_pointing_cursor_until_it_leaves() {
        let island = expanded_island();
        let mut feed = PointerFeed::default();
        let link = refresh_link_centre(&island);
        let beside = LogicalPosition::new(island.get_island_x() + 4.0, island.get_island_y() + 4.0);

        assert_eq!(feed.feed(&island, Some(link)), Some(true));
        assert_eq!(feed.feed(&island, Some(link)), None);
        assert_eq!(feed.feed(&island, Some(beside)), Some(false));
        assert_eq!(feed.feed(&island, Some(link)), Some(true));
        assert_eq!(feed.feed(&island, None), Some(false));
        assert!(!island.get_wants_pointer());
    }
}
