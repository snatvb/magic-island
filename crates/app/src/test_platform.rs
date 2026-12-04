use std::cell::{Cell, RefCell};
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(Vec::new()) };
    static NEXT_REPAINT: Cell<RepaintBufferType> = const { Cell::new(RepaintBufferType::NewBuffer) };
}

struct SoftwarePlatform;

impl slint::platform::Platform for SoftwarePlatform {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        let repaint = NEXT_REPAINT.with(|next| next.replace(RepaintBufferType::NewBuffer));
        let window = MinimalSoftwareWindow::new(repaint);
        WINDOWS.with(|windows| windows.borrow_mut().push(window.clone()));
        Ok(window)
    }
}

pub fn install() {
    let _ = slint::platform::set_platform(Box::new(SoftwarePlatform));
}

pub fn reuse_the_buffer_of_the_next_window() {
    NEXT_REPAINT.with(|next| next.set(RepaintBufferType::ReusedBuffer));
}

pub fn render_last_window(width: u32, height: u32) {
    let _ = render_last_window_to_buffer(width, height);
}

pub fn render_last_window_to_buffer(width: u32, height: u32) -> Vec<slint::Rgb8Pixel> {
    let mut buffer = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
    if let Some(window) = last_window() {
        redraw_into(&window, &mut buffer, width, height);
    }
    buffer
}

pub fn last_window() -> Option<Rc<MinimalSoftwareWindow>> {
    WINDOWS.with(|windows| windows.borrow().last().cloned())
}

pub fn redraw_into(
    window: &MinimalSoftwareWindow,
    buffer: &mut [slint::Rgb8Pixel],
    width: u32,
    height: u32,
) {
    window.set_size(slint::PhysicalSize::new(width, height));
    slint::platform::WindowAdapter::request_redraw(window);
    window.draw_if_needed(|renderer| {
        renderer.render(buffer, width as usize);
    });
}
