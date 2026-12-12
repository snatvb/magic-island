use std::sync::Once;

use magic_island_shared::cursor::IslandCursor;
use objc2::rc::Retained;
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
    fn show(&self, cursor: IslandCursor);
}

struct AppKitCursor;

impl CursorSystem for AppKitCursor {
    fn enable_cursor_in_background(&self) -> CgError {
        set_cursor_in_background()
    }

    fn show(&self, cursor: IslandCursor) {
        appkit_cursor(cursor).set();
    }
}

fn appkit_cursor(cursor: IslandCursor) -> Retained<NSCursor> {
    match cursor {
        IslandCursor::Arrow => NSCursor::arrowCursor(),
        IslandCursor::Pointing => NSCursor::pointingHandCursor(),
        IslandCursor::OpenHand => NSCursor::openHandCursor(),
        IslandCursor::ClosedHand => NSCursor::closedHandCursor(),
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

fn show_island_cursor(background: &Once, system: &impl CursorSystem, cursor: IslandCursor) {
    background.call_once(|| {
        let status = system.enable_cursor_in_background();
        if status != 0 {
            eprintln!(
                "the cursor stays with the active app: SetsCursorInBackground failed with {status}"
            );
        }
    });
    system.show(cursor);
}

pub fn set_island_cursor(cursor: IslandCursor) {
    show_island_cursor(&BACKGROUND_CURSOR, &AppKitCursor, cursor);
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
        Show(IslandCursor),
    }

    impl CursorSystem for RecordingCursor {
        fn enable_cursor_in_background(&self) -> CgError {
            self.steps.borrow_mut().push(CursorStep::EnableInBackground);
            0
        }

        fn show(&self, cursor: IslandCursor) {
            self.steps.borrow_mut().push(CursorStep::Show(cursor));
        }
    }

    #[test]
    fn the_background_cursor_is_enabled_once_before_the_first_cursor_change() {
        let background = Once::new();
        let cursor = RecordingCursor::default();

        show_island_cursor(&background, &cursor, IslandCursor::Pointing);
        show_island_cursor(&background, &cursor, IslandCursor::Arrow);

        assert_eq!(
            *cursor.steps.borrow(),
            vec![
                CursorStep::EnableInBackground,
                CursorStep::Show(IslandCursor::Pointing),
                CursorStep::Show(IslandCursor::Arrow),
            ]
        );
    }

    #[test]
    fn every_island_cursor_kind_reaches_the_system_as_given() {
        let background = Once::new();
        let cursor = RecordingCursor::default();

        for kind in [
            IslandCursor::OpenHand,
            IslandCursor::ClosedHand,
            IslandCursor::Pointing,
            IslandCursor::Arrow,
        ] {
            show_island_cursor(&background, &cursor, kind);
        }

        assert_eq!(
            *cursor.steps.borrow(),
            vec![
                CursorStep::EnableInBackground,
                CursorStep::Show(IslandCursor::OpenHand),
                CursorStep::Show(IslandCursor::ClosedHand),
                CursorStep::Show(IslandCursor::Pointing),
                CursorStep::Show(IslandCursor::Arrow),
            ]
        );
    }

    #[test]
    fn the_private_connection_property_links_and_accepts_the_background_cursor() {
        assert_eq!(set_cursor_in_background(), 0);
    }
}
