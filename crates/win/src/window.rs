use std::num::NonZeroIsize;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, LWA_ALPHA, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
};

use magic_island_shared::screen::ScreenRect;

#[derive(Clone, Copy, Debug)]
pub struct WindowHandle(HWND);

impl WindowHandle {
    pub fn from_raw(raw: NonZeroIsize) -> Self {
        Self(HWND(raw.get() as *mut _))
    }
}

pub fn make_non_activating(window: WindowHandle) {
    unsafe {
        let extended_style = GetWindowLongPtrW(window.0, GWL_EXSTYLE);
        SetWindowLongPtrW(
            window.0,
            GWL_EXSTYLE,
            extended_style | WS_EX_NOACTIVATE.0 as isize,
        );
    }
}

pub fn set_over_menu_bar(_window: WindowHandle, _over: bool) {}

pub fn make_layered(window: WindowHandle) {
    unsafe {
        let extended_style = GetWindowLongPtrW(window.0, GWL_EXSTYLE);
        SetWindowLongPtrW(
            window.0,
            GWL_EXSTYLE,
            extended_style | WS_EX_LAYERED.0 as isize,
        );
        let _ = SetLayeredWindowAttributes(window.0, COLORREF(0), 255, LWA_ALPHA);
    }
}

pub fn set_click_through(window: WindowHandle, through: bool) {
    unsafe {
        let extended_style = GetWindowLongPtrW(window.0, GWL_EXSTYLE);
        let updated = if through {
            extended_style | WS_EX_TRANSPARENT.0 as isize
        } else {
            extended_style & !(WS_EX_TRANSPARENT.0 as isize)
        };
        SetWindowLongPtrW(window.0, GWL_EXSTYLE, updated);
    }
}

pub fn set_window_shown(window: WindowHandle, shown: bool) {
    let command = if shown { SW_SHOWNOACTIVATE } else { SW_HIDE };
    unsafe {
        let _ = ShowWindow(window.0, command);
    }
}

pub fn window_shown(window: WindowHandle) -> bool {
    unsafe { IsWindowVisible(window.0).as_bool() }
}

pub fn window_origin(window: WindowHandle) -> Option<(i32, i32)> {
    let mut rect = RECT::default();
    unsafe { GetWindowRect(window.0, &mut rect).ok() }.map(|_| (rect.left, rect.top))
}

pub fn primary_top_center_anchor(top_margin: i32) -> ScreenRect {
    let monitor = primary_monitor_rect();
    let center_x = (monitor.left + monitor.right).div_euclid(2);
    let top = monitor.top + top_margin;
    ScreenRect {
        left: center_x,
        right: center_x,
        top,
        bottom: top,
    }
}

pub fn primary_work_area() -> ScreenRect {
    rect_from(primary_monitor_info().rcWork)
}

pub fn set_window_rect(window: WindowHandle, rect: ScreenRect) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(
            window.0,
            None,
            rect.left,
            rect.top,
            rect.width(),
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    }
}

pub fn move_window(window: WindowHandle, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(
            window.0,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

fn primary_monitor_rect() -> ScreenRect {
    rect_from(primary_monitor_info().rcMonitor)
}

fn primary_monitor_info() -> MONITORINFO {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info
}

fn rect_from(rect: RECT) -> ScreenRect {
    ScreenRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}

pub fn colorref(red: u8, green: u8, blue: u8) -> u32 {
    u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16)
}

pub fn paint_title_bar(window: WindowHandle, caption: u32, text: u32, border: u32) {
    set_dword_attribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
    set_dword_attribute(window, DWMWA_CAPTION_COLOR, caption);
    set_dword_attribute(window, DWMWA_TEXT_COLOR, text);
    set_dword_attribute(window, DWMWA_BORDER_COLOR, border);
}

fn set_dword_attribute(window: WindowHandle, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            window.0,
            attribute,
            (&value as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colourref_keeps_red_lowest_and_blue_highest() {
        assert_eq!(colorref(0x11, 0x22, 0x33), 0x0033_2211);
    }
}
