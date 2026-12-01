use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use agent_island_core::spring::SpringValue;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::IslandWindow;
use crate::hover_driver::FRAME_EVERY;

pub struct PresenceDriver {
    _frames: Rc<Timer>,
}

pub fn presence_target(running: bool) -> f32 {
    if running { 1.0 } else { 0.0 }
}

impl PresenceDriver {
    pub fn start(island: &IslandWindow) -> Self {
        let resting = presence_target(island.get_running());
        let motion = Rc::new(RefCell::new(SpringValue::new(resting)));
        island.set_running_presence(resting);

        let frames = Rc::new(Timer::default());
        let frame_weak = island.as_weak();
        let frame_motion = motion.clone();
        let frame_timer = Rc::downgrade(&frames);
        frames.start(TimerMode::Repeated, FRAME_EVERY, move || {
            let Some(island) = frame_weak.upgrade() else {
                return;
            };
            island.set_running_presence(frame_motion.borrow_mut().advance(Instant::now()));
            if frame_motion.borrow().is_settled()
                && let Some(timer) = frame_timer.upgrade()
            {
                timer.stop();
            }
        });
        frames.stop();

        let change_weak = island.as_weak();
        let change_frames = Rc::downgrade(&frames);
        island.on_running_changed(move || {
            let Some(island) = change_weak.upgrade() else {
                return;
            };
            motion
                .borrow_mut()
                .retarget(presence_target(island.get_running()), Instant::now());
            if let Some(frames) = change_frames.upgrade()
                && !frames.running()
            {
                frames.restart();
            }
        });

        PresenceDriver { _frames: frames }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_island_shows_its_marks_fully() {
        assert_eq!(presence_target(true), 1.0);
    }

    #[test]
    fn an_idle_island_hides_its_marks() {
        assert_eq!(presence_target(false), 0.0);
    }
}
