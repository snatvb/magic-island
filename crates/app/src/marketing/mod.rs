use std::error::Error;
use std::path::Path;

use slint::platform::software_renderer::RepaintBufferType;

use crate::offscreen;

mod backdrop;
mod canvas;
mod invented;
mod png;
mod stage;
mod stills;
mod usage_page;

pub fn render_stills(dir: &Path) -> Result<(), Box<dyn Error>> {
    offscreen::install(new_buffer);
    stills::render(dir)
}

fn new_buffer() -> RepaintBufferType {
    RepaintBufferType::NewBuffer
}
