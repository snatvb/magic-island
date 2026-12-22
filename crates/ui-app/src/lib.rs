slint::include_modules!();

#[macro_use]
extern crate magic_island_log;

mod about;
mod agent_look;
pub mod app_window;
pub mod chart;
#[cfg(test)]
mod color_picker;
pub mod compare_window;
#[cfg(test)]
mod font_tests;
#[cfg(test)]
mod island_link_tests;
#[cfg(test)]
mod link_text;
pub mod main_menu;
#[cfg(test)]
mod pill_tests;
#[cfg(test)]
mod press_feedback;
pub mod ring_palette;
pub mod settings_window;
#[cfg(test)]
mod test_prices;
pub mod update;
pub mod usage_window;
