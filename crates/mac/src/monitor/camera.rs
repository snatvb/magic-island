use objc2_foundation::{NSPoint, NSRect, NSSize};

pub fn camera_housing(frame: NSRect, safe_top: f64, left: NSRect, right: NSRect) -> Option<NSRect> {
    if safe_top <= 0.0 || left.size.width <= 0.0 || right.size.width <= 0.0 {
        return None;
    }
    let camera_left = frame.origin.x + left.size.width;
    let camera_width = right.origin.x - (left.origin.x + left.size.width);
    if camera_width <= 0.0 {
        return None;
    }
    let frame_top = frame.origin.y + frame.size.height;
    Some(NSRect::new(
        NSPoint::new(camera_left, frame_top - safe_top),
        NSSize::new(camera_width, safe_top),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Case {
        name: &'static str,
        frame: NSRect,
        safe_top: f64,
        left: NSRect,
        right: NSRect,
        camera: Option<NSRect>,
    }

    fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
        NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
    }

    fn measured() -> Case {
        Case {
            name: "measured notched screen",
            frame: rect(0.0, 0.0, 1728.0, 1117.0),
            safe_top: 32.0,
            left: rect(0.0, 1085.0, 771.0, 32.0),
            right: rect(956.0, 1085.0, 772.0, 32.0),
            camera: Some(rect(771.0, 1085.0, 185.0, 32.0)),
        }
    }

    fn cases() -> Vec<Case> {
        vec![
            measured(),
            Case {
                name: "built-in screen at negative x moves the camera with it",
                frame: rect(-1728.0, 0.0, 1728.0, 1117.0),
                left: rect(-1728.0, 1085.0, 771.0, 32.0),
                right: rect(-772.0, 1085.0, 772.0, 32.0),
                camera: Some(rect(-957.0, 1085.0, 185.0, 32.0)),
                ..measured()
            },
            Case {
                name: "built-in screen below the primary moves the camera with it",
                frame: rect(0.0, 900.0, 1728.0, 1117.0),
                left: rect(0.0, 1985.0, 771.0, 32.0),
                right: rect(956.0, 1985.0, 772.0, 32.0),
                camera: Some(rect(771.0, 1985.0, 185.0, 32.0)),
                ..measured()
            },
            Case {
                name: "no safe area top means no notch",
                safe_top: 0.0,
                camera: None,
                ..measured()
            },
            Case {
                name: "zero-width left area means no notch",
                left: rect(0.0, 1085.0, 0.0, 32.0),
                camera: None,
                ..measured()
            },
            Case {
                name: "zero-width right area means no notch",
                right: rect(956.0, 1085.0, 0.0, 32.0),
                camera: None,
                ..measured()
            },
            Case {
                name: "right area starting before the left one ends means no notch",
                right: rect(700.0, 1085.0, 1028.0, 32.0),
                camera: None,
                ..measured()
            },
        ]
    }

    #[test]
    fn the_camera_housing_is_the_gap_between_the_auxiliary_areas() {
        for case in cases() {
            let camera = camera_housing(case.frame, case.safe_top, case.left, case.right);
            assert_eq!(camera, case.camera, "{}", case.name);
        }
    }
}
