use std::rc::Rc;

use chrono::{DateTime, Utc};
use magic_island_island::IslandSnapshot;
use magic_island_island::usage::UsageReport;
use slint::ComponentHandle;
use slint::platform::WindowEvent;
use slint::platform::software_renderer::{MinimalSoftwareWindow, PremultipliedRgbaColor};

use super::canvas::Canvas;
use super::window_frame::round_corners;
use magic_island_ui_app::AppWindow;
use magic_island_ui_app::usage_window::{
    UsageHandle, UsagePanel, deliver, new_usage_window, push_limits, usage_handle,
};
use magic_island_ui_kit::offscreen;

const WINDOW_LOGICAL_WIDTH: f32 = 880.0;
const WINDOW_LOGICAL_HEIGHT: f32 = 720.0;

pub struct UsagePage {
    _window: AppWindow,
    surface: Rc<MinimalSoftwareWindow>,
    handle: UsageHandle,
    _panel: Rc<UsagePanel>,
    scale: f32,
}

impl UsagePage {
    pub fn new(scale: f32) -> UsagePage {
        let window = new_usage_window().expect("usage window on the offscreen platform");
        let surface = offscreen::last_window().expect("usage window adapter");
        window
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged {
                scale_factor: scale,
            });
        let handle = usage_handle();
        let panel = UsagePanel::new(handle.clone());
        panel.attach(&window);
        panel.open(&window);
        UsagePage {
            _window: window,
            surface,
            handle,
            _panel: panel,
            scale,
        }
    }

    pub fn show(&self, snapshot: &IslandSnapshot, now: DateTime<Utc>, report: UsageReport) {
        push_limits(&self.handle, &snapshot.limit_groups, now);
        deliver(&self.handle, report);
    }

    pub fn render(&self) -> Canvas {
        window_picture(&self.surface, WINDOW_LOGICAL_HEIGHT, self.scale)
    }
}

pub fn window_picture(surface: &MinimalSoftwareWindow, logical_height: f32, scale: f32) -> Canvas {
    let width = (WINDOW_LOGICAL_WIDTH * scale).round() as u32;
    let height = (logical_height * scale).round() as u32;
    let mut pixels = vec![PremultipliedRgbaColor::default(); (width * height) as usize];
    offscreen::redraw_into(surface, &mut pixels, width, height);
    let mut canvas = Canvas {
        width,
        height,
        pixels,
    };
    round_corners(&mut canvas, scale);
    canvas
}
