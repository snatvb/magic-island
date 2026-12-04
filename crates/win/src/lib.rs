mod autostart;
mod fullscreen;
mod geometry;
mod input;
pub mod instance;
pub mod job;
mod monitor;
mod spot;
mod thread;
mod window;

pub use autostart::{
    RUN_KEY, autostart_command, carry_over_autostart, disable_autostart, enable_autostart,
};
pub use fullscreen::{WindowFacts, foreground_window_facts, is_fullscreen};
pub use geometry::{
    HorizontalAnchor, PhysicalSize, ScreenRect, VerticalAnchor, anchored_rect, top_center_origin,
};
pub use input::{ctrl_pressed, cursor_position, double_click_time};
pub use monitor::{Monitor, monitor_at, monitor_bounds_at, monitors};
pub use spot::{Spot, free_spot, nearest_snap, snap_spot, spot_from_point};
pub use thread::run_in_background_mode;
pub use window::{
    WindowHandle, colorref, make_layered, make_non_activating, move_window, paint_title_bar,
    primary_top_center_anchor, primary_work_area, set_click_through, set_window_rect,
    set_window_shown, window_origin, window_shown,
};
