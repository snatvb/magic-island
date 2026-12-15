use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use magic_island_motion::Side;
use magic_island_motion::hover::{CollapsedRect, HoverMotion, pointer_inside};
use magic_island_shared::cursor::{CursorFacts, ShownCursor, island_cursor};
use magic_island_shared::screen::ScreenRect;

use magic_island_ui_kit::platform::{
    cursor_position, drag_modifier_pressed, set_click_through, set_island_cursor, window_origin,
    window_shown,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::IslandWindow;
use crate::drag::drag_in_progress;
use crate::placement::Placed;
use crate::position::island_screen_rect;

mod pointer_feed;

use pointer_feed::{PointerFeed, window_local};

pub const POLL_NEAR: Duration = Duration::from_millis(30);
pub const POLL_FAR: Duration = Duration::from_millis(200);
pub const NEAR_MARGIN: f64 = 64.0;
pub const FRAME_EVERY: Duration = Duration::from_millis(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointerReport {
    pub inside: bool,
    pub ctrl: bool,
    pub click_through: bool,
}

pub fn pointer_report(
    shown: bool,
    over_collapsed: bool,
    ctrl: bool,
    last: (bool, bool),
) -> Option<PointerReport> {
    let inside = shown && over_collapsed;
    if (inside, ctrl) == last {
        return None;
    }
    Some(PointerReport {
        inside,
        ctrl,
        click_through: !inside,
    })
}

pub fn poll_interval(
    cursor: (i32, i32),
    window: ScreenRect,
    margin: i32,
    settled: bool,
) -> Duration {
    if !settled {
        return POLL_NEAR;
    }
    let near = cursor.0 >= window.left - margin
        && cursor.0 < window.right + margin
        && cursor.1 >= window.top - margin
        && cursor.1 < window.bottom + margin;
    if near { POLL_NEAR } else { POLL_FAR }
}

pub struct HoverDriver {
    motion: Rc<RefCell<HoverMotion>>,
    poll: Rc<Timer>,
    frames: Rc<Timer>,
}

impl HoverDriver {
    pub fn start(island: &IslandWindow, initial: Side, placed: Rc<Cell<Option<Placed>>>) -> Self {
        let motion = Rc::new(RefCell::new(HoverMotion::new(initial)));
        island.set_expansion(motion.borrow().expansion());

        let frames = Rc::new(Timer::default());
        let frame_weak = island.as_weak();
        let frame_motion = motion.clone();
        let frame_timer = frames.clone();
        frames.start(TimerMode::Repeated, FRAME_EVERY, move || {
            let Some(island) = frame_weak.upgrade() else {
                return;
            };
            let expansion = frame_motion.borrow_mut().advance(Instant::now());
            island.set_expansion(expansion);
            if frame_motion.borrow().is_settled() {
                frame_timer.stop();
            }
        });
        frames.stop();

        let reported = Rc::new(Cell::new((false, false)));
        let poll_weak = island.as_weak();
        let poll_motion = motion.clone();
        let poll_frames = frames.clone();
        let poll_placed = placed;
        let mut pointer_feed = PointerFeed::default();
        let mut shown_cursor = ShownCursor::default();
        let poll = Rc::new(Timer::default());
        let poll_self = Rc::downgrade(&poll);
        poll.start(TimerMode::Repeated, POLL_NEAR, move || {
            let Some(placed) = poll_placed.get() else {
                return;
            };
            let Some(island) = poll_weak.upgrade() else {
                return;
            };
            let Some(cursor) = cursor_position() else {
                return;
            };
            let Some(origin) = window_origin(placed.handle) else {
                return;
            };
            let collapsed = CollapsedRect {
                x: island.get_island_x(),
                y: island.get_island_y(),
                width: island.get_island_width(),
                height: island.get_island_height(),
            };
            let shown = window_shown(placed.handle);
            let over_collapsed = pointer_inside(origin, collapsed, placed.scale, cursor);
            let ctrl = drag_modifier_pressed();
            if let Some(report) = pointer_report(shown, over_collapsed, ctrl, reported.get()) {
                reported.set((report.inside, report.ctrl));
                set_click_through(placed.handle, report.click_through);
                poll_motion
                    .borrow_mut()
                    .pointer(report.inside, report.ctrl, Instant::now());
                if !poll_frames.running() {
                    poll_frames.restart();
                }
            }
            let (inside, modifier_held) = reported.get();
            let local = inside.then(|| window_local(origin, placed.scale, cursor));
            pointer_feed.feed(&island, local);
            let wanted = island_cursor(CursorFacts {
                pointer_inside: inside,
                modifier_held,
                dragging: drag_in_progress(),
                wants_pointing: pointer_feed.pointing(),
            });
            if let Some(kind) = shown_cursor.change_to(wanted) {
                set_island_cursor(kind);
            }
            let window = island_screen_rect(
                origin,
                CollapsedRect {
                    x: 0.0,
                    y: 0.0,
                    width: placed.frame.width,
                    height: placed.frame.height,
                },
                placed.scale,
            );
            let margin = (NEAR_MARGIN * placed.scale).round() as i32;
            let wanted = poll_interval(cursor, window, margin, poll_motion.borrow().is_settled());
            if let Some(poll_self) = poll_self.upgrade()
                && wanted != poll_self.interval()
            {
                poll_self.set_interval(wanted);
            }
        });

        HoverDriver {
            motion,
            poll,
            frames,
        }
    }

    pub fn side(&self) -> Side {
        self.motion.borrow().side()
    }
}

impl Drop for HoverDriver {
    fn drop(&mut self) {
        self.poll.stop();
        self.frames.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: ScreenRect = ScreenRect {
        left: 1707,
        top: 8,
        right: 2133,
        bottom: 215,
    };
    const MARGIN: i32 = 64;

    fn report(inside: bool, ctrl: bool, click_through: bool) -> PointerReport {
        PointerReport {
            inside,
            ctrl,
            click_through,
        }
    }

    #[test]
    fn pointer_report_reports_the_cursor_over_a_shown_island() {
        assert_eq!(
            pointer_report(true, true, false, (false, false)),
            Some(report(true, false, false))
        );
    }

    #[test]
    fn pointer_report_opens_click_through_when_the_cursor_leaves_the_island() {
        assert_eq!(
            pointer_report(true, false, false, (true, false)),
            Some(report(false, false, true))
        );
    }

    #[test]
    fn pointer_report_stays_silent_when_nothing_changed() {
        assert_eq!(pointer_report(true, true, false, (true, false)), None);
    }

    #[test]
    fn pointer_report_reports_ctrl_pressed_over_the_island() {
        assert_eq!(
            pointer_report(true, true, true, (true, false)),
            Some(report(true, true, false))
        );
    }

    #[test]
    fn pointer_report_counts_a_hidden_island_as_outside() {
        assert_eq!(pointer_report(false, true, false, (false, false)), None);
    }

    #[test]
    fn pointer_report_opens_click_through_when_the_island_hides_under_the_cursor() {
        assert_eq!(
            pointer_report(false, true, false, (true, false)),
            Some(report(false, false, true))
        );
    }

    fn near(cursor: (i32, i32)) -> Duration {
        poll_interval(cursor, WINDOW, MARGIN, true)
    }

    #[test]
    fn poll_interval_is_near_for_a_cursor_inside_the_window() {
        assert_eq!(near((1900, 30)), POLL_NEAR);
    }

    #[test]
    fn poll_interval_is_near_at_exactly_the_left_margin() {
        assert_eq!(near((1643, 8)), POLL_NEAR);
    }

    #[test]
    fn poll_interval_is_far_one_pixel_past_the_left_margin() {
        assert_eq!(near((1642, 8)), POLL_FAR);
    }

    #[test]
    fn poll_interval_is_near_at_the_last_pixel_past_the_right_edge() {
        assert_eq!(near((2196, 100)), POLL_NEAR);
    }

    #[test]
    fn poll_interval_is_far_at_the_right_edge_plus_the_margin() {
        assert_eq!(near((2197, 100)), POLL_FAR);
    }

    #[test]
    fn poll_interval_is_near_at_the_last_pixel_past_the_bottom_edge() {
        assert_eq!(near((1900, 278)), POLL_NEAR);
    }

    #[test]
    fn poll_interval_is_far_at_the_bottom_edge_plus_the_margin() {
        assert_eq!(near((1900, 279)), POLL_FAR);
    }

    #[test]
    fn poll_interval_is_near_just_above_the_top_edge_inside_the_margin() {
        assert_eq!(near((1900, 7)), POLL_NEAR);
    }

    #[test]
    fn poll_interval_is_near_while_the_motion_is_unsettled() {
        assert_eq!(poll_interval((100, 1500), WINDOW, MARGIN, false), POLL_NEAR);
    }

    #[test]
    fn poll_interval_is_far_for_a_distant_settled_cursor() {
        assert_eq!(poll_interval((100, 1500), WINDOW, MARGIN, true), POLL_FAR);
    }
}
