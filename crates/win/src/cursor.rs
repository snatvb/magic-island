use magic_island_shared::cursor::IslandCursor;
use windows::Win32::UI::WindowsAndMessaging::{
    IDC_ARROW, IDC_HAND, IDC_SIZEALL, LoadCursorW, SetCursor,
};

fn stock_cursor(cursor: IslandCursor) -> windows::core::PCWSTR {
    match cursor {
        IslandCursor::Arrow => IDC_ARROW,
        IslandCursor::Pointing => IDC_HAND,
        IslandCursor::OpenHand | IslandCursor::ClosedHand => IDC_SIZEALL,
    }
}

pub fn set_island_cursor(cursor: IslandCursor) {
    if let Ok(stock) = unsafe { LoadCursorW(None, stock_cursor(cursor)) } {
        unsafe {
            SetCursor(Some(stock));
        }
    }
}
