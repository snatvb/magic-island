#![cfg(windows)]

use magic_island_shared::screen::IslandSize;

mod autostart;
mod cursor;
mod fonts;
mod fullscreen;
mod http;
mod input;
mod install;
pub mod instance;
pub mod job;
mod monitor;
mod process;
mod shell;
mod thread;
mod window;

pub use autostart::{
    RUN_KEY, autostart_command, carry_over_autostart, disable_autostart, enable_autostart,
};
pub use cursor::*;
pub use fonts::font_families;
pub use fullscreen::{WindowFacts, foreground_window_facts, is_fullscreen};
pub use http::{http_get, http_post};
pub use input::{cursor_position, double_click_time, drag_modifier_pressed};
pub use install::*;
pub use monitor::{Monitor, monitor_at, monitor_bounds_at, monitors};
pub use process::running_process;
pub use shell::{copy_text, open_url, os_version, reveal_file};
pub use thread::{leave_background_mode, run_in_background_mode};
pub use window::{
    WindowHandle, colorref, make_layered, make_non_activating, move_window, paint_title_bar,
    primary_top_center_anchor, primary_work_area, set_click_through, set_over_menu_bar,
    set_window_rect, set_window_shown, window_origin, window_shown,
};

pub const ISLAND_SIZES: &[IslandSize] = &[
    IslandSize::P50,
    IslandSize::P75,
    IslandSize::P100,
    IslandSize::P125,
    IslandSize::P150,
];
pub const DEFAULT_ISLAND_SIZE: IslandSize = IslandSize::P100;
pub const HAS_MENU_BAR: bool = false;
pub const DRAG_KEYS: &str = "Ctrl";
pub const DEFAULT_FONT_FAMILY: Option<&str> = Some("Bahnschrift");
pub const HOME_VAR: &str = "USERPROFILE";
