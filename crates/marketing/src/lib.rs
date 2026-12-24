use std::error::Error;
use std::path::Path;

use slint::platform::software_renderer::RepaintBufferType;

use magic_island_ui_kit::offscreen;

mod backdrop;
mod canvas;
mod invented;
mod labs_page;
mod machines;
mod png;
mod stage;
mod stills;
mod timeline;
mod usage_page;
mod video;
mod window_frame;

pub fn render(dir: &Path) -> Result<(), Box<dyn Error>> {
    offscreen::install(new_buffer);
    stills::render(dir)?;
    machines::render(dir)?;
    video::render(dir)
}

fn new_buffer() -> RepaintBufferType {
    RepaintBufferType::NewBuffer
}
