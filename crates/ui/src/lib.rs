slint::include_modules!();

#[macro_use]
extern crate magic_island_log;

pub mod about;
pub mod agent_colour;
pub mod app_window;
pub mod bridge;
#[cfg(test)]
mod color_picker;
pub mod display_watch;
pub mod drag;
pub mod drag_hint;
#[cfg(test)]
mod drag_hint_tests;
#[cfg(test)]
mod dropdown;
pub mod dump;
#[cfg(test)]
mod expanded_frame_tests;
pub mod font;
pub mod hover_driver;
#[cfg(test)]
mod island_expansion_tests;
#[cfg(test)]
mod island_notice_tests;
pub mod island_size;
pub mod limit_notices;
#[cfg(test)]
mod link_text;
pub mod main_menu;
#[cfg(test)]
mod notch_ears_tests;
pub mod odometer;
pub mod offscreen;
#[cfg(test)]
mod pill_centre_tests;
#[cfg(test)]
mod pill_tests;
pub mod placement;
pub mod platform;
pub mod position;
pub mod presence_driver;
#[cfg(test)]
mod press_feedback;
pub mod ring_palette;
pub mod settings_window;
#[cfg(any(test, feature = "test-platform"))]
pub mod test_platform;
pub mod tray;
pub mod update;
pub mod usage_window;
