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

pub fn presence_frame(motion: &mut SpringValue, now: Instant) -> (f32, bool) {
    let value = motion.advance(now);
    (value, !motion.is_settled())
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
            let (value, keeps_running) = {
                let mut motion = frame_motion.borrow_mut();
                presence_frame(&mut motion, Instant::now())
            };
            island.set_running_presence(value);
            if !keeps_running && let Some(timer) = frame_timer.upgrade() {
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
    use agent_island_core::motion::SETTLE;
    use std::time::Duration;

    #[test]
    fn a_running_island_shows_its_marks_fully() {
        assert_eq!(presence_target(true), 1.0);
    }

    #[test]
    fn an_idle_island_hides_its_marks() {
        assert_eq!(presence_target(false), 0.0);
    }

    #[test]
    fn a_frame_keeps_the_timer_running_while_the_spring_moves() {
        let start = Instant::now();
        let mut motion = SpringValue::new(0.0);
        motion.retarget(1.0, start);
        assert_eq!(presence_frame(&mut motion, start), (0.0, true));
        let (value, keeps_running) =
            presence_frame(&mut motion, start + Duration::from_millis(100));
        assert!(value > 0.0 && value < 1.0, "{value}");
        assert!(keeps_running);
    }

    #[test]
    fn a_frame_stops_the_timer_once_the_spring_settles() {
        let start = Instant::now();
        let mut motion = SpringValue::new(0.0);
        motion.retarget(1.0, start);
        assert_eq!(presence_frame(&mut motion, start + SETTLE), (1.0, false));
    }

    #[test]
    fn a_frame_on_a_settled_spring_stops_at_once() {
        let mut motion = SpringValue::new(1.0);
        assert_eq!(presence_frame(&mut motion, Instant::now()), (1.0, false));
    }
}
