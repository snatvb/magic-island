use std::sync::Once;

use objc2_app_kit::NSCursor;
use objc2_core_foundation::{CFBoolean, CFString, CFType};

type ConnectionId = i32;
type CgError = i32;

// Private CoreGraphics API: AppKit sets the cursor only for the active app, and the island app is never active.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSMainConnectionID() -> ConnectionId;
    fn CGSSetConnectionProperty(
        connection: ConnectionId,
        target: ConnectionId,
        key: &CFString,
        value: &CFType,
    ) -> CgError;
}

static BACKGROUND_CURSOR: Once = Once::new();

fn set_cursor_in_background() -> CgError {
    let key = CFString::from_static_str("SetsCursorInBackground");
    let value: &CFType = CFBoolean::new(true);
    unsafe {
        let connection = CGSMainConnectionID();
        CGSSetConnectionProperty(connection, connection, &key, value)
    }
}

fn allow_cursor_in_background() {
    BACKGROUND_CURSOR.call_once(|| {
        let status = set_cursor_in_background();
        if status != 0 {
            eprintln!(
                "the cursor stays with the active app: SetsCursorInBackground failed with {status}"
            );
        }
    });
}

pub fn set_pointing_cursor(pointing: bool) {
    allow_cursor_in_background();
    let cursor = if pointing {
        NSCursor::pointingHandCursor()
    } else {
        NSCursor::arrowCursor()
    };
    cursor.set();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_private_connection_property_links_and_accepts_the_background_cursor() {
        assert_eq!(set_cursor_in_background(), 0);
    }
}
