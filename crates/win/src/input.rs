use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, GetKeyState, VK_CONTROL};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

pub fn drag_modifier_pressed() -> bool {
    unsafe { GetKeyState(VK_CONTROL.0 as i32) < 0 }
}

pub fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    unsafe { GetCursorPos(&mut point).ok() }.map(|_| (point.x, point.y))
}

pub fn double_click_time() -> std::time::Duration {
    std::time::Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }))
}
