use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, TargetPixel};

pub type RepaintSource = fn() -> RepaintBufferType;

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(Vec::new()) };
    static VIRTUAL_NOW: Cell<Option<Duration>> = const { Cell::new(None) };
}

static STARTED: OnceLock<Instant> = OnceLock::new();

struct OffscreenPlatform {
    repaint: RepaintSource,
}

impl slint::platform::Platform for OffscreenPlatform {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new((self.repaint)());
        WINDOWS.with(|windows| windows.borrow_mut().push(window.clone()));
        Ok(window)
    }

    fn duration_since_start(&self) -> Duration {
        now()
    }
}

pub fn install(repaint: RepaintSource) -> bool {
    slint::platform::set_platform(Box::new(OffscreenPlatform { repaint })).is_ok()
}

pub fn now() -> Duration {
    VIRTUAL_NOW
        .with(Cell::get)
        .unwrap_or_else(|| STARTED.get_or_init(Instant::now).elapsed())
}

pub fn set_virtual_time(elapsed: Duration) {
    VIRTUAL_NOW.with(|clock| clock.set(Some(elapsed)));
}

const CLOCK_STEP: Duration = Duration::from_millis(10);

pub fn run_until(until: Duration) {
    loop {
        set_virtual_time(until.min(now() + CLOCK_STEP));
        slint::platform::update_timers_and_animations();
        if now() >= until {
            break;
        }
    }
}

pub fn last_window() -> Option<Rc<MinimalSoftwareWindow>> {
    WINDOWS.with(|windows| windows.borrow().last().cloned())
}

pub fn redraw_into<P: TargetPixel>(
    window: &MinimalSoftwareWindow,
    buffer: &mut [P],
    width: u32,
    height: u32,
) {
    window.set_size(slint::PhysicalSize::new(width, height));
    slint::platform::WindowAdapter::request_redraw(window);
    window.draw_if_needed(|renderer| {
        renderer.render(buffer, width as usize);
    });
}
