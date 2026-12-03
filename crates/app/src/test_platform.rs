use std::cell::RefCell;
use std::rc::Rc;

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};

thread_local! {
    static WINDOWS: RefCell<Vec<Rc<MinimalSoftwareWindow>>> = const { RefCell::new(Vec::new()) };
}

struct SoftwarePlatform;

impl slint::platform::Platform for SoftwarePlatform {
    fn create_window_adapter(
        &self,
    ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        WINDOWS.with(|windows| windows.borrow_mut().push(window.clone()));
        Ok(window)
    }
}

pub fn install() {
    let _ = slint::platform::set_platform(Box::new(SoftwarePlatform));
}

pub fn render_last_window(width: u32, height: u32) {
    let _ = render_last_window_to_buffer(width, height);
}

pub fn render_last_window_to_buffer(width: u32, height: u32) -> Vec<slint::Rgb8Pixel> {
    WINDOWS.with(|windows| {
        let Some(window) = windows.borrow().last().cloned() else {
            return Vec::new();
        };
        window.set_size(slint::PhysicalSize::new(width, height));
        slint::platform::WindowAdapter::request_redraw(&*window);
        let mut buffer = vec![slint::Rgb8Pixel::default(); (width * height) as usize];
        window.draw_if_needed(|renderer| {
            renderer.render(&mut buffer, width as usize);
        });
        buffer
    })
}
