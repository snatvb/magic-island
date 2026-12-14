use slint::winit_030::winit::dpi::PhysicalPosition;
use slint::winit_030::winit::event::{ElementState, WindowEvent};
use slint::winit_030::{EventResult, WinitWindowAccessor};

use crate::AppWindow;
use slint::ComponentHandle;

pub fn watch(window: &AppWindow) {
    let mut cursor: Option<PhysicalPosition<f64>> = None;
    window
        .window()
        .on_winit_window_event(move |slint_window, event| {
            if let WindowEvent::CursorMoved { position, .. } = event {
                cursor = Some(*position);
            }
            if let Some(line) = input_line(event, cursor) {
                log_line!("app window: {line}");
            }
            if repaints_on(event) {
                slint_window.with_winit_window(|winit_window| winit_window.request_redraw());
            }
            EventResult::Propagate
        });
}

pub fn repaints_on(event: &WindowEvent) -> bool {
    matches!(
        event,
        WindowEvent::CursorMoved { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::Focused(_)
            | WindowEvent::Occluded(_)
            | WindowEvent::CursorEntered { .. }
            | WindowEvent::CursorLeft { .. }
    )
}

pub fn input_line(event: &WindowEvent, cursor: Option<PhysicalPosition<f64>>) -> Option<String> {
    match event {
        WindowEvent::MouseInput { state, button, .. } => {
            let action = match state {
                ElementState::Pressed => "press",
                ElementState::Released => "release",
            };
            let at = cursor.map_or_else(
                || "unknown".to_string(),
                |position| format!("{:.0},{:.0}", position.x, position.y),
            );
            Some(format!("{action} {button:?} at {at}"))
        }
        WindowEvent::Focused(focused) => Some(format!("focused {focused}")),
        WindowEvent::Occluded(occluded) => Some(format!("occluded {occluded}")),
        WindowEvent::CursorLeft { .. } => Some("cursor left".to_string()),
        WindowEvent::CursorEntered { .. } => Some("cursor entered".to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::winit_030::winit::dpi::PhysicalPosition;

    #[test]
    fn window_state_changes_are_logged_and_motion_is_not() {
        let at = Some(PhysicalPosition::new(10.0, 20.0));
        let cases = [
            (WindowEvent::Focused(false), Some("focused false")),
            (WindowEvent::Occluded(true), Some("occluded true")),
            (WindowEvent::Moved(PhysicalPosition::new(1, 2)), None),
        ];
        for (event, expected) in cases {
            assert_eq!(input_line(&event, at).as_deref(), expected, "{event:?}");
        }
    }

    #[test]
    fn input_repaints_but_the_window_own_redraw_does_not() {
        let cases = [
            (WindowEvent::Focused(true), true),
            (WindowEvent::Occluded(false), true),
            (WindowEvent::RedrawRequested, false),
            (WindowEvent::Moved(PhysicalPosition::new(1, 2)), false),
        ];
        for (event, expected) in cases {
            assert_eq!(repaints_on(&event), expected, "{event:?}");
        }
    }
}
