use super::*;
use objc2_foundation::NSSize;

pub(crate) struct TwoScreens {
    pub name: &'static str,
    pub primary: ScreenFrame,
    pub secondary: ScreenFrame,
    pub cursor_on_secondary: NSPoint,
    pub primary_pixels: ScreenRect,
    pub secondary_pixels: ScreenRect,
}

impl TwoScreens {
    pub fn desktop(&self) -> Desktop {
        Desktop::from_frames(&[self.primary, self.secondary]).expect("two screens")
    }
}

const fn screen(x: f64, y: f64, width: f64, height: f64, scale: f64) -> ScreenFrame {
    ScreenFrame {
        frame: NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)),
        scale,
    }
}

const fn pixels(left: i32, top: i32, right: i32, bottom: i32) -> ScreenRect {
    ScreenRect {
        left,
        top,
        right,
        bottom,
    }
}

pub(crate) const MIXED_SCALE_LAYOUTS: [TwoScreens; 3] = [
    TwoScreens {
        name: "plain right of a retina primary",
        primary: screen(0.0, 0.0, 1440.0, 900.0, 2.0),
        secondary: screen(1440.0, 0.0, 1920.0, 1080.0, 1.0),
        cursor_on_secondary: NSPoint::new(2000.0, 500.0),
        primary_pixels: pixels(0, 0, 2880, 1800),
        secondary_pixels: pixels(2880, -180, 4800, 900),
    },
    TwoScreens {
        name: "plain below a retina primary",
        primary: screen(0.0, 0.0, 1440.0, 900.0, 2.0),
        secondary: screen(0.0, -1080.0, 1920.0, 1080.0, 1.0),
        cursor_on_secondary: NSPoint::new(1000.0, -500.0),
        primary_pixels: pixels(0, 0, 2880, 1800),
        secondary_pixels: pixels(0, 1800, 1920, 2880),
    },
    TwoScreens {
        name: "retina left of a plain primary",
        primary: screen(0.0, 0.0, 1920.0, 1080.0, 1.0),
        secondary: screen(-1440.0, 0.0, 1440.0, 900.0, 2.0),
        cursor_on_secondary: NSPoint::new(-500.0, 400.0),
        primary_pixels: pixels(0, 0, 1920, 1080),
        secondary_pixels: pixels(-2880, 180, 0, 1980),
    },
];

const RETINA: ScreenFrame = screen(0.0, 0.0, 1440.0, 900.0, 2.0);

fn retina_desktop() -> Desktop {
    Desktop::from_frames(&[RETINA]).expect("one screen")
}

fn overlaps(a: ScreenRect, b: ScreenRect) -> bool {
    let overlap_x = a.left < b.right && b.left < a.right;
    let overlap_y = a.top < b.bottom && b.top < a.bottom;
    overlap_x && overlap_y
}

#[test]
fn a_frame_at_the_bottom_left_lands_at_the_bottom_of_the_screen() {
    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(100.0, 50.0));
    assert_eq!(
        retina_desktop().screen_rect(frame),
        pixels(0, 1700, 200, 1800)
    );
}

#[test]
fn a_point_round_trips_through_cocoa() {
    let desktop = retina_desktop();
    let cocoa = desktop.cocoa_point(300, 40);
    assert_eq!(cocoa, NSPoint::new(150.0, 880.0));
    assert_eq!(desktop.screen_point(cocoa), (300, 40));
}

#[test]
fn quartz_bounds_scale_by_the_screen_scale() {
    let bounds = NSRect::new(NSPoint::new(10.0, 20.0), NSSize::new(100.0, 50.0));
    assert_eq!(
        retina_desktop().screen_rect_of_quartz(bounds),
        pixels(20, 40, 220, 140)
    );
}

#[test]
fn mixed_scale_screens_do_not_overlap_in_screen_pixels() {
    for layout in MIXED_SCALE_LAYOUTS {
        let desktop = layout.desktop();
        let a = desktop.screen_rect(layout.primary.frame);
        let b = desktop.screen_rect(layout.secondary.frame);
        assert!(
            !overlaps(a, b),
            "{}: primary {a:?} overlaps secondary {b:?}",
            layout.name
        );
    }
}

#[test]
fn each_screen_is_its_points_times_its_own_scale_and_touches_its_neighbour() {
    for layout in MIXED_SCALE_LAYOUTS {
        let desktop = layout.desktop();
        let found = (
            desktop.screen_rect(layout.primary.frame),
            desktop.screen_rect(layout.secondary.frame),
        );
        let expected = (layout.primary_pixels, layout.secondary_pixels);
        assert_eq!(found, expected, "{}", layout.name);
    }
}

#[test]
fn a_pixel_round_trips_through_cocoa_on_every_screen() {
    for layout in MIXED_SCALE_LAYOUTS {
        let desktop = layout.desktop();
        for rect in [layout.primary_pixels, layout.secondary_pixels] {
            let corners = [
                (rect.left, rect.top),
                (rect.right - 1, rect.bottom - 1),
                (rect.left + 7, rect.bottom - 3),
            ];
            for (x, y) in corners {
                let cocoa = desktop.cocoa_point(x, y);
                assert_eq!(desktop.screen_point(cocoa), (x, y), "{}", layout.name);
            }
        }
    }
}
