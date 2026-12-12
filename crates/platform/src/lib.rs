#[cfg(target_os = "macos")]
pub use magic_island_mac::*;
#[cfg(windows)]
pub use magic_island_win::*;
