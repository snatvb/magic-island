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

trait CursorSystem {
    fn enable_cursor_in_background(&self) -> CgError;
    fn show(&self, pointing: bool);
}

struct AppKitCursor;

impl CursorSystem for AppKitCursor {
    fn enable_cursor_in_background(&self) -> CgError {
        set_cursor_in_background()
    }

    fn show(&self, pointing: bool) {
        let cursor = if pointing {
            NSCursor::pointingHandCursor()
        } else {
            NSCursor::arrowCursor()
        };
        cursor.set();
    }
}

fn set_cursor_in_background() -> CgError {
    let key = CFString::from_static_str("SetsCursorInBackground");
    let value: &CFType = CFBoolean::new(true);
    unsafe {
        let connection = CGSMainConnectionID();
        CGSSetConnectionProperty(connection, connection, &key, value)
    }
}

fn show_pointing_cursor(background: &Once, system: &impl CursorSystem, pointing: bool) {
    background.call_once(|| {
        let status = system.enable_cursor_in_background();
        if status != 0 {
            eprintln!(
                "the cursor stays with the active app: SetsCursorInBackground failed with {status}"
            );
        }
    });
    system.show(pointing);
}

pub fn set_pointing_cursor(pointing: bool) {
    show_pointing_cursor(&BACKGROUND_CURSOR, &AppKitCursor, pointing);
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct RecordingCursor {
        steps: RefCell<Vec<CursorStep>>,
    }

    #[derive(Debug, PartialEq)]
    enum CursorStep {
        EnableInBackground,
        Show(bool),
    }

    impl CursorSystem for RecordingCursor {
        fn enable_cursor_in_background(&self) -> CgError {
            self.steps.borrow_mut().push(CursorStep::EnableInBackground);
            0
        }

        fn show(&self, pointing: bool) {
            self.steps.borrow_mut().push(CursorStep::Show(pointing));
        }
    }

    #[test]
    fn the_background_cursor_is_enabled_once_before_the_first_cursor_change() {
        let background = Once::new();
        let cursor = RecordingCursor::default();

        show_pointing_cursor(&background, &cursor, true);
        show_pointing_cursor(&background, &cursor, false);

        assert_eq!(
            *cursor.steps.borrow(),
            vec![
                CursorStep::EnableInBackground,
                CursorStep::Show(true),
                CursorStep::Show(false),
            ]
        );
    }

    #[test]
    fn the_private_connection_property_links_and_accepts_the_background_cursor() {
        assert_eq!(set_cursor_in_background(), 0);
    }
}
