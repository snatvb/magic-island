#![cfg(target_os = "macos")]

use magic_island_shared::screen::IslandSize;

mod activation;
mod autostart;
pub mod coords;
mod cursor;
mod fonts;
mod fullscreen;
mod http;
mod input;
mod install;
mod main_menu;
mod monitor;
mod process;
mod shell;
mod thread;
mod window;

pub use activation::*;
pub use autostart::*;
pub use cursor::*;
pub use fonts::*;
pub use fullscreen::*;
pub use http::*;
pub use input::*;
pub use install::*;
pub use magic_island_unix::{instance, job};
pub use main_menu::*;
pub use monitor::*;
pub use process::*;
pub use shell::*;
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
pub const HAS_MENU_BAR: bool = true;
pub const DRAG_KEYS: &str = "Ctrl or ⌘";
pub const DEFAULT_FONT_FAMILY: Option<&str> = None;
pub const HOME_VAR: &str = "HOME";
