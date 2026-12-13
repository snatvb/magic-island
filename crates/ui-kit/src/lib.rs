#[macro_use]
extern crate magic_island_log;

pub mod actions;
pub mod agent_colour;
pub mod font_choice;
pub mod island_control;
pub mod island_size;
pub mod limit_text;
pub mod offscreen;
pub mod palette;
pub mod platform;
pub mod ring;
#[cfg(any(test, feature = "test-platform"))]
pub mod test_platform;
pub mod update_hub;
pub mod window;

#[cfg(test)]
slint::include_modules!();

#[cfg(test)]
mod dropdown_tests;
#[cfg(test)]
mod icons_tests;
#[cfg(test)]
mod limit_text_tests;
#[cfg(test)]
mod popover_tests;
#[cfg(test)]
mod ring_tests;
#[cfg(test)]
mod select_list_tests;
#[cfg(test)]
mod select_tests;
