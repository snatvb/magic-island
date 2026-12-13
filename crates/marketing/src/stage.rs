use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use magic_island_island::IslandSnapshot;
use magic_island_motion::spring::SpringValue;
use magic_island_motion::{LogicalSize, frame_size};
use slint::ComponentHandle;
use slint::platform::WindowEvent;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};

use super::canvas::Canvas;
use super::invented;
use magic_island_protocol::SpeedWindowSwitches;
use magic_island_ui_island::bridge::{DisplaySwitches, IslandOdometers};
use magic_island_ui_island::presence_driver::presence_target;
use magic_island_ui_island::{IslandWindow, font, ring_palette};
use magic_island_ui_kit::offscreen;
use magic_island_ui_kit::palette;

const COLLAPSED_HEIGHT: f32 = 36.0;
const MEASURE_SIDE: f32 = 1000.0;

pub struct Stage {
    island: IslandWindow,
    window: Rc<MinimalSoftwareWindow>,
    odometers: IslandOdometers,
    switches: DisplaySwitches,
    scale: f32,
    epoch: Duration,
    origin: Instant,
    running_presence: RefCell<SpringValue>,
    speed_presence: RefCell<SpringValue>,
}

impl Stage {
    pub fn new(scale: f32) -> Stage {
        let island = IslandWindow::new().expect("island on the offscreen platform");
        island
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        let settings = invented::settings();
        font::apply_saved(&island, None);
        ring_palette::apply(&island, &palette::for_settings(&settings));
        let window = offscreen::last_window().expect("island window adapter");
        let speed = SpeedWindowSwitches::from_settings(&settings);
        Stage {
            island,
            window,
            odometers: IslandOdometers::default(),
            switches: DisplaySwitches::new(speed),
            scale,
            epoch: offscreen::now(),
            origin: Instant::now(),
            running_presence: RefCell::new(SpringValue::new(0.0)),
            speed_presence: RefCell::new(SpringValue::new(0.0)),
        }
    }

    pub fn present(
        &self,
        snapshot: &IslandSnapshot,
        now: DateTime<Utc>,
        expansion: f32,
        clock: Duration,
    ) {
        offscreen::set_virtual_time(self.epoch + clock);
        let (collapsed, expanded) = self.switches.views(snapshot, now);
        self.odometers.show_collapsed(&self.island, &collapsed);
        self.odometers.show_expanded(&self.island, &expanded);
        self.island.set_expansion(expansion);
        self.drive_presence(clock);
        slint::platform::update_timers_and_animations();
    }

    fn drive_presence(&self, clock: Duration) {
        let at = self.origin + clock;
        let running = self.island.get_running();
        let speed_shown = !self.island.get_speed().is_empty();
        let running_value = {
            let mut motion = self.running_presence.borrow_mut();
            motion.retarget(presence_target(running), at);
            motion.advance(at)
        };
        let speed_value = {
            let mut motion = self.speed_presence.borrow_mut();
            motion.retarget(presence_target(speed_shown), at);
            motion.advance(at)
        };
        self.island.set_running_presence(running_value);
        self.island.set_speed_presence(speed_value);
    }

    pub fn frame_size(&self, snapshot: &IslandSnapshot, now: DateTime<Utc>) -> LogicalSize {
        self.present(snapshot, now, 1.0, Duration::ZERO);
        self.render(LogicalSize {
            width: MEASURE_SIDE,
            height: MEASURE_SIDE,
        });
        let expanded = LogicalSize {
            width: self.island.get_expanded_width(),
            height: self.island.get_expanded_height(),
        };
        frame_size(COLLAPSED_HEIGHT, expanded, None)
    }

    pub fn render(&self, frame: LogicalSize) -> Canvas {
        let width = even_physical(frame.width * self.scale);
        let height = (frame.height * self.scale).ceil() as u32;
        let mut pixels = vec![PremultipliedRgbaColor::default(); (width * height) as usize];
        offscreen::redraw_into(&self.window, &mut pixels, width, height);
        Canvas {
            width,
            height,
            pixels,
        }
    }
}

fn even_physical(value: f32) -> u32 {
    let rounded = value.ceil() as u32;
    rounded + rounded % 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invented::{VIDEO_START, at, prices, snapshot};
    use magic_island_island::Collapsed;

    const EARLIER_STAGE_CLOCK: Duration = Duration::from_secs(40);
    const SETTLED: Duration = Duration::from_secs(5);

    fn idle(usd: f64) -> IslandSnapshot {
        IslandSnapshot {
            collapsed: Collapsed::Idle { usd: Some(usd) },
            ..snapshot(at(VIDEO_START), &[], &prices())
        }
    }

    fn channels(canvas: &Canvas) -> Vec<[u8; 4]> {
        canvas
            .pixels
            .iter()
            .map(|pixel| [pixel.red, pixel.green, pixel.blue, pixel.alpha])
            .collect()
    }

    #[test]
    fn a_later_stage_lands_the_amount_on_the_new_value() {
        magic_island_ui_kit::test_platform::install();
        let now = at(VIDEO_START);
        let earlier = Stage::new(1.0);
        earlier.present(&idle(13.96), now, 0.0, EARLIER_STAGE_CLOCK);
        let stage = Stage::new(1.0);
        let frame = stage.frame_size(&idle(13.96), now);
        stage.present(&idle(13.96), now, 0.0, Duration::ZERO);
        let before = channels(&stage.render(frame));
        stage.present(&idle(0.42), now, 0.0, SETTLED);
        let after = channels(&stage.render(frame));
        let reference = Stage::new(1.0);
        reference.present(&idle(0.42), now, 0.0, Duration::ZERO);
        let target = channels(&reference.render(frame));
        assert_ne!(before, target, "$13.96 and $0.42 must not render alike");
        assert_eq!(after, target, "the amount did not land on $0.42");
    }
}
