use std::num::NonZeroIsize;

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
    SetWindowLongPtrW, SetWindowPos, WS_EX_NOACTIVATE,
};

use crate::geometry::{PhysicalSize, ScreenRect, top_center_origin};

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

pub fn move_to_top_center_of_primary_monitor(
    window: WindowHandle,
    size: PhysicalSize,
    top_margin: i32,
) -> windows::core::Result<()> {
    let monitor = primary_monitor_rect();
    let (x, y) = top_center_origin(monitor, size, top_margin);
    unsafe {
        SetWindowPos(
            window.0,
            None,
            x,
            y,
            size.width,
            size.height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    }
}

fn primary_monitor_rect() -> ScreenRect {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    let rect = info.rcMonitor;
    ScreenRect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    }
}
