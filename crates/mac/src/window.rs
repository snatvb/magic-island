use std::ffi::c_void;
use std::io;
use std::ptr::NonNull;

use magic_island_core::screen::ScreenRect;

#[derive(Clone, Copy, Debug)]
pub struct WindowHandle(NonNull<c_void>);

impl WindowHandle {
    pub fn from_ns_view(ns_view: NonNull<c_void>) -> Self {
        Self(ns_view)
    }

    pub fn ns_view(self) -> NonNull<c_void> {
        self.0
    }
}

pub fn make_non_activating(_window: WindowHandle) {}

pub fn make_layered(_window: WindowHandle) {}

pub fn set_click_through(_window: WindowHandle, _through: bool) {}

pub fn set_window_shown(_window: WindowHandle, _shown: bool) {}

pub fn window_shown(_window: WindowHandle) -> bool {
    true
}

pub fn window_origin(_window: WindowHandle) -> Option<(i32, i32)> {
    None
}

pub fn primary_work_area() -> ScreenRect {
    ScreenRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

pub fn set_window_rect(_window: WindowHandle, _rect: ScreenRect) -> io::Result<()> {
    Ok(())
}

pub fn move_window(_window: WindowHandle, _x: i32, _y: i32) {}

pub fn colorref(red: u8, green: u8, blue: u8) -> u32 {
    u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16)
}

pub fn paint_title_bar(_window: WindowHandle, _caption: u32, _text: u32, _border: u32) {}
