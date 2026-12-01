use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use agent_island_core::hover::{HoverMotion, PillRect, pointer_inside};
use agent_island_core::motion::Side;
use agent_island_win::{
    ctrl_pressed, cursor_position, set_click_through, window_origin, window_shown,
};
use slint::{ComponentHandle, Timer, TimerMode};

use crate::IslandWindow;
use crate::placement::Placed;

pub const POLL_EVERY: Duration = Duration::from_millis(30);
pub const FRAME_EVERY: Duration = Duration::from_millis(8);

pub struct HoverDriver {
    motion: Rc<RefCell<HoverMotion>>,
    poll: Timer,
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
        let poll = Timer::default();
        poll.start(TimerMode::Repeated, POLL_EVERY, move || {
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
            let pill = PillRect {
                x: island.get_pill_x(),
                y: island.get_pill_y(),
                width: island.get_pill_width(),
                height: island.get_pill_height(),
            };
            let inside =
                window_shown(placed.handle) && pointer_inside(origin, pill, placed.scale, cursor);
            let ctrl = ctrl_pressed();
            if reported.get() == (inside, ctrl) {
                return;
            }
            reported.set((inside, ctrl));
            set_click_through(placed.handle, !inside);
            poll_motion
                .borrow_mut()
                .pointer(inside, ctrl, Instant::now());
            if !poll_frames.running() {
                poll_frames.restart();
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
