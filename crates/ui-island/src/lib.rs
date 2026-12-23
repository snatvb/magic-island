#[macro_use]
extern crate magic_island_log;

slint::include_modules!();

pub mod agent_look;
pub mod bridge;
pub mod control;
pub mod display_watch;
pub mod drag;
pub mod drag_hint;
#[cfg(test)]
mod drag_hint_tests;
pub mod dump;
#[cfg(test)]
mod expanded_frame_tests;
pub mod font;
pub mod hover_driver;
#[cfg(test)]
mod island_expansion_tests;
#[cfg(test)]
mod island_notice_tests;
mod island_size;
pub mod limit_notices;
#[cfg(test)]
mod notch_ears_tests;
mod odometer;
#[cfg(test)]
mod pill_centre_tests;
pub mod placement;
mod position;
pub mod presence_driver;
pub mod ring_palette;
#[cfg(any(test, feature = "test-platform"))]
pub mod test_platform;
pub mod tray;
pub mod update;
#[cfg(test)]
mod update_button_tests;
