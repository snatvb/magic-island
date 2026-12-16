use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::time::Instant;

use magic_island_motion::spring::SpringValue;
use slint::{ComponentHandle, Timer, TimerMode};

use crate::IslandWindow;
use crate::hover_driver::FRAME_EVERY;

pub struct PresenceDriver {
    _frames: Rc<Timer>,
}

struct PresenceHost {
    clock: Rc<dyn Fn() -> Instant>,
}

impl PresenceHost {
    fn live() -> Self {
        PresenceHost {
            clock: Rc::new(Instant::now),
        }
    }
}

pub fn presence_target(shown: bool) -> f32 {
    if shown { 1.0 } else { 0.0 }
}

pub fn presence_frame(motion: &mut SpringValue, now: Instant) -> (f32, bool) {
    let value = motion.advance(now);
    (value, !motion.is_settled())
}

fn chase(motion: &Rc<RefCell<SpringValue>>, frames: &Weak<Timer>, now: Instant, target: f32) {
    motion.borrow_mut().retarget(target, now);
    if let Some(frames) = frames.upgrade()
        && !frames.running()
    {
        frames.restart();
    }
}

impl PresenceDriver {
    pub fn start(island: &IslandWindow) -> Self {
        Self::start_with(island, PresenceHost::live())
    }

    fn start_with(island: &IslandWindow, host: PresenceHost) -> Self {
        let clock = host.clock;
        let running_rest = presence_target(island.get_running());
        let speed_rest = presence_target(!island.get_speed().is_empty());
        let motion = Rc::new(RefCell::new(SpringValue::new(running_rest)));
        let speed_motion = Rc::new(RefCell::new(SpringValue::new(speed_rest)));
        island.set_running_presence(running_rest);
        island.set_speed_presence(speed_rest);

        let frames = Rc::new(Timer::default());
        let frame_weak = island.as_weak();
        let frame_motion = motion.clone();
        let frame_speed = speed_motion.clone();
        let frame_timer = Rc::downgrade(&frames);
        let frame_clock = clock.clone();
        frames.start(TimerMode::Repeated, FRAME_EVERY, move || {
            let Some(island) = frame_weak.upgrade() else {
                return;
            };
            let now = frame_clock();
            let (value, running_moves) = presence_frame(&mut frame_motion.borrow_mut(), now);
            let (speed_value, speed_moves) = presence_frame(&mut frame_speed.borrow_mut(), now);
            island.set_running_presence(value);
            island.set_speed_presence(speed_value);
            if !running_moves
                && !speed_moves
                && let Some(timer) = frame_timer.upgrade()
            {
                timer.stop();
            }
        });
        frames.stop();

        let change_weak = island.as_weak();
        let change_frames = Rc::downgrade(&frames);
        let change_clock = clock.clone();
        island.on_running_changed(move || {
            let Some(island) = change_weak.upgrade() else {
                return;
            };
            chase(
                &motion,
                &change_frames,
                change_clock(),
                presence_target(island.get_running()),
            );
        });

        let speed_weak = island.as_weak();
        let speed_frames = Rc::downgrade(&frames);
        island.on_speed_changed(move || {
            let Some(island) = speed_weak.upgrade() else {
                return;
            };
            chase(
                &speed_motion,
                &speed_frames,
                clock(),
                presence_target(!island.get_speed().is_empty()),
            );
        });

        PresenceDriver { _frames: frames }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_motion::SETTLE;
    use magic_island_ui_kit::offscreen;
    use std::time::Duration;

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

    #[test]
    fn an_island_showing_a_speed_starts_with_the_speed_fully_there() {
        magic_island_ui_kit::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_running(true);
        island.set_speed("240 t/s".into());
        PresenceDriver::start(&island);
        assert_eq!(island.get_running_presence(), 1.0);
        assert_eq!(island.get_speed_presence(), 1.0);
    }

    #[test]
    fn an_island_without_a_speed_starts_with_the_speed_gone() {
        magic_island_ui_kit::test_platform::install();
        let island = IslandWindow::new().expect("island on the software platform");
        island.set_running(true);
        PresenceDriver::start(&island);
        assert_eq!(island.get_speed_presence(), 0.0);
    }

    fn virtual_host() -> PresenceHost {
        let base = Instant::now();
        PresenceHost {
            clock: Rc::new(move || base + offscreen::now()),
        }
    }

    fn run_frames_until_settled() {
        let until = offscreen::now() + SETTLE;
        while offscreen::now() < until {
            offscreen::set_virtual_time(offscreen::now() + FRAME_EVERY);
            slint::platform::update_timers_and_animations();
        }
    }

    #[test]
    fn a_running_or_speed_change_settles_the_speed_mark_on_its_target() {
        magic_island_ui_kit::test_platform::install();
        let cases = [(true, "", "240 t/s", 1.0), (true, "240 t/s", "", 0.0)];
        for (running, speed_before, speed_after, want) in cases {
            let island = IslandWindow::new().expect("island on the software platform");
            island.set_speed(speed_before.into());
            let _driver = PresenceDriver::start_with(&island, virtual_host());
            island.set_running(running);
            island.invoke_running_changed();
            island.set_speed(speed_after.into());
            island.invoke_speed_changed();
            run_frames_until_settled();
            assert_eq!(
                island.get_speed_presence(),
                want,
                "running {running}, speed {speed_before:?} -> {speed_after:?}",
            );
        }
    }
}
