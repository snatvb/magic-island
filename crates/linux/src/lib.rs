#![cfg(target_os = "linux")]

mod http;
mod process;
mod thread;

pub use http::*;
pub use magic_island_unix::{instance, job};
pub use process::*;
pub use thread::*;

pub const HOME_VAR: &str = "HOME";
