use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use magic_island_motion::hover::{CollapsedRect, HoverMotion, pointer_inside};
use magic_island_motion::{LogicalSize, Side};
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
const NEAR_PILL_MARGIN: f64 = 160.0;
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

fn watched_area_and_margin(
    side: Side,
    pill: CollapsedRect,
    frame: LogicalSize,
    window_origin: (i32, i32),
    scale: f64,
) -> (ScreenRect, i32) {
    let (area, margin) = match side {
        Side::Collapsed => (pill, NEAR_PILL_MARGIN),
        Side::Expanded => (
            CollapsedRect {
                x: 0.0,
                y: 0.0,
                width: frame.width,
                height: frame.height,
            },
            NEAR_MARGIN,
        ),
    };
    (
        island_screen_rect(window_origin, area, scale),
        (margin * scale).round() as i32,
    )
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
            let motion = poll_motion.borrow();
            let (area, margin) = watched_area_and_margin(
                motion.side(),
                collapsed,
                placed.frame,
                origin,
                placed.scale,
            );
            let wanted = poll_interval(cursor, area, margin, motion.is_settled());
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
    fn pointer_report_follows_the_cursor_and_ctrl_changes() {
        let rows = [
            (
                "cursor over a shown island",
                true,
                true,
                false,
                (false, false),
                Some(report(true, false, false)),
            ),
            (
                "cursor leaves the island",
                true,
                false,
                false,
                (true, false),
                Some(report(false, false, true)),
            ),
            ("nothing changed", true, true, false, (true, false), None),
            (
                "ctrl pressed over the island",
                true,
                true,
                true,
                (true, false),
                Some(report(true, true, false)),
            ),
            (
                "hidden island counts as outside",
                false,
                true,
                false,
                (false, false),
                None,
            ),
            (
                "island hides under the cursor",
                false,
                true,
                false,
                (true, false),
                Some(report(false, false, true)),
            ),
        ];
        for (name, shown, over_collapsed, ctrl, last, expected) in rows {
            assert_eq!(
                pointer_report(shown, over_collapsed, ctrl, last),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn a_collapsed_island_watches_its_pill_and_an_expanded_one_its_frame() {
        use Side::{Collapsed, Expanded};
        let pill = CollapsedRect {
            x: 200.0,
            y: 8.0,
            width: 100.0,
            height: 36.0,
        };
        let frame = LogicalSize {
            width: 500.0,
            height: 1_000.0,
        };
        let beside_the_frame_only = (1_510, 700);
        let far = (3_000, 1_400);
        let rows = [
            (Collapsed, 1.0, (1_250, 20), POLL_NEAR),
            (Collapsed, 1.0, (1_040, 20), POLL_NEAR),
            (Collapsed, 1.0, (1_039, 20), POLL_FAR),
            (Collapsed, 1.0, (1_250, 203), POLL_NEAR),
            (Collapsed, 1.0, (1_250, 204), POLL_FAR),
            (Collapsed, 1.0, beside_the_frame_only, POLL_FAR),
            (Collapsed, 1.0, far, POLL_FAR),
            (Collapsed, 1.5, (1_060, 20), POLL_NEAR),
            (Collapsed, 1.5, (1_059, 20), POLL_FAR),
            (Expanded, 1.0, beside_the_frame_only, POLL_NEAR),
            (Expanded, 1.0, (936, 700), POLL_NEAR),
            (Expanded, 1.0, (935, 700), POLL_FAR),
            (Expanded, 1.0, far, POLL_FAR),
            (Expanded, 1.5, (904, 700), POLL_NEAR),
            (Expanded, 1.5, (903, 700), POLL_FAR),
        ];
        for (side, scale, cursor, expected) in rows {
            let (area, margin) = watched_area_and_margin(side, pill, frame, (1_000, 0), scale);
            let interval = poll_interval(cursor, area, margin, true);
            assert_eq!(interval, expected, "{side:?}, scale {scale}, {cursor:?}");
        }
    }

    #[test]
    fn poll_interval_follows_the_cursor_distance_and_settling() {
        let rows = [
            ("inside the window", (1900, 30), true, POLL_NEAR),
            ("exactly at the left margin", (1643, 8), true, POLL_NEAR),
            ("one pixel past the left margin", (1642, 8), true, POLL_FAR),
            (
                "last pixel past the right edge",
                (2196, 100),
                true,
                POLL_NEAR,
            ),
            ("right edge plus the margin", (2197, 100), true, POLL_FAR),
            (
                "last pixel past the bottom edge",
                (1900, 278),
                true,
                POLL_NEAR,
            ),
            ("bottom edge plus the margin", (1900, 279), true, POLL_FAR),
            (
                "just above the top edge, inside the margin",
                (1900, 7),
                true,
                POLL_NEAR,
            ),
            (
                "unsettled motion, far cursor",
                (100, 1500),
                false,
                POLL_NEAR,
            ),
            ("settled motion, far cursor", (100, 1500), true, POLL_FAR),
        ];
        for (name, cursor, settled, expected) in rows {
            assert_eq!(
                poll_interval(cursor, WINDOW, MARGIN, settled),
                expected,
                "{name}"
            );
        }
    }
}
