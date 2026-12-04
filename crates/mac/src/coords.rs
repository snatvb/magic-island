use magic_island_core::screen::ScreenRect;
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSPoint, NSRect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Desktop {
    pub primary_height_points: f64,
    pub scale: f64,
}

impl Desktop {
    pub fn current(scale: f64) -> Option<Desktop> {
        let main_thread = MainThreadMarker::new()?;
        let primary = NSScreen::screens(main_thread).firstObject()?;
        Some(Desktop {
            primary_height_points: primary.frame().size.height,
            scale,
        })
    }

    pub fn screen_rect(self, cocoa_frame: NSRect) -> ScreenRect {
        let top_points =
            self.primary_height_points - (cocoa_frame.origin.y + cocoa_frame.size.height);
        ScreenRect {
            left: self.pixels(cocoa_frame.origin.x),
            top: self.pixels(top_points),
            right: self.pixels(cocoa_frame.origin.x + cocoa_frame.size.width),
            bottom: self.pixels(top_points + cocoa_frame.size.height),
        }
    }

    pub fn screen_point(self, cocoa_point: NSPoint) -> (i32, i32) {
        (
            self.pixels(cocoa_point.x),
            self.pixels(self.primary_height_points - cocoa_point.y),
        )
    }

    pub fn cocoa_point(self, x: i32, y: i32) -> NSPoint {
        NSPoint::new(
            f64::from(x) / self.scale,
            self.primary_height_points - f64::from(y) / self.scale,
        )
    }

    fn pixels(self, points: f64) -> i32 {
        (points * self.scale).round() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::NSSize;

    const RETINA: Desktop = Desktop {
        primary_height_points: 900.0,
        scale: 2.0,
    };

    #[test]
    fn a_frame_at_the_bottom_left_lands_at_the_bottom_of_the_screen() {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 50.0));
        let rect = RETINA.screen_rect(frame);
        assert_eq!(
            rect,
            ScreenRect {
                left: 0,
                top: 1700,
                right: 200,
                bottom: 1800,
            }
        );
    }

    #[test]
    fn a_point_round_trips_through_cocoa() {
        let cocoa = RETINA.cocoa_point(300, 40);
        assert_eq!(cocoa, NSPoint::new(150.0, 880.0));
        assert_eq!(RETINA.screen_point(cocoa), (300, 40));
    }
}
