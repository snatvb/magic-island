#![cfg(target_os = "macos")]

use magic_island_core::settings::IslandSize;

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

pub const ISLAND_SIZES: &[IslandSize] = &[
    IslandSize::MenuBar,
    IslandSize::P50,
    IslandSize::P75,
    IslandSize::P100,
    IslandSize::P125,
    IslandSize::P150,
];
pub const DEFAULT_ISLAND_SIZE: IslandSize = IslandSize::MenuBar;
pub const HOME_VAR: &str = "HOME";
