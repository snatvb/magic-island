#![cfg(target_os = "macos")]

mod autostart;
pub mod coords;
mod fullscreen;
mod input;
pub mod instance;
pub mod job;
mod monitor;
mod thread;
mod window;

pub use autostart::*;
pub use fullscreen::*;
pub use input::*;
pub use monitor::*;
pub use thread::*;
pub use window::*;

pub const HOME_VAR: &str = "HOME";
