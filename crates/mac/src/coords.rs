use magic_island_shared::screen::ScreenRect;
use objc2::MainThreadMarker;
use objc2_app_kit::NSScreen;
use objc2_foundation::{NSArray, NSPoint, NSRect};

use crate::monitor::nearest_index;

const GAP_SCALE: f64 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenFrame {
    pub frame: NSRect,
    pub scale: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Desktop {
    primary_height_points: f64,
    primary: MappedScreen,
    others: Vec<MappedScreen>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MappedScreen {
    top_left_points: NSRect,
    pixel_origin: NSPoint,
    scale: f64,
}

#[derive(Clone, Copy, Debug)]
struct Span {
    start: f64,
    end: f64,
    scale: f64,
}

impl Desktop {
    pub fn current() -> Option<Desktop> {
        let main_thread = MainThreadMarker::new()?;
        Desktop::of_screens(&NSScreen::screens(main_thread))
    }

    pub fn of_screens(screens: &NSArray<NSScreen>) -> Option<Desktop> {
        let frames: Vec<ScreenFrame> = screens.iter().map(|screen| frame_of(&screen)).collect();
        Desktop::from_frames(&frames)
    }

    pub fn from_frames(frames: &[ScreenFrame]) -> Option<Desktop> {
        let primary_height_points = frames.first()?.frame.size.height;
        let flipped: Vec<ScreenFrame> = frames
            .iter()
            .map(|screen| flip_frame(primary_height_points, *screen))
            .collect();
        let x_spans: Vec<Span> = flipped.iter().map(horizontal_span).collect();
        let y_spans: Vec<Span> = flipped.iter().map(vertical_span).collect();
        let mut mapped = flipped.iter().map(|screen| MappedScreen {
            top_left_points: screen.frame,
            pixel_origin: NSPoint::new(
                pixel_offset(&x_spans, screen.frame.origin.x),
                pixel_offset(&y_spans, screen.frame.origin.y),
            ),
            scale: screen.scale,
        });
        Some(Desktop {
            primary_height_points,
            primary: mapped.next()?,
            others: mapped.collect(),
        })
    }

    pub fn screen_rect(&self, cocoa_frame: NSRect) -> ScreenRect {
        self.screen_rect_of_quartz(flip_rect(self.primary_height_points, cocoa_frame))
    }

    pub fn screen_rect_of_quartz(&self, bounds: NSRect) -> ScreenRect {
        let top_left = bounds.origin;
        let bottom_right = NSPoint::new(
            top_left.x + bounds.size.width,
            top_left.y + bounds.size.height,
        );
        let screen = self.screen_holding(top_left);
        let (left, top) = screen.pixel(top_left);
        let (right, bottom) = screen.pixel(bottom_right);
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn screen_point(&self, cocoa_point: NSPoint) -> (i32, i32) {
        let point = NSPoint::new(cocoa_point.x, self.primary_height_points - cocoa_point.y);
        self.screen_holding(point).pixel(point)
    }

    pub fn cocoa_point(&self, x: i32, y: i32) -> NSPoint {
        let point = self.screen_at_pixel(x, y).point(x, y);
        NSPoint::new(point.x, self.primary_height_points - point.y)
    }

    fn screens(&self) -> impl Iterator<Item = &MappedScreen> {
        std::iter::once(&self.primary).chain(&self.others)
    }

    fn screen_holding(&self, point: NSPoint) -> &MappedScreen {
        if let Some(screen) = self.screens().find(|screen| screen.holds(point)) {
            return screen;
        }
        self.screens()
            .min_by(|a, b| {
                a.distance_squared(point)
                    .total_cmp(&b.distance_squared(point))
            })
            .unwrap_or(&self.primary)
    }

    fn screen_at_pixel(&self, x: i32, y: i32) -> &MappedScreen {
        let pixel_rects: Vec<ScreenRect> = self.screens().map(MappedScreen::pixel_rect).collect();
        nearest_index(&pixel_rects, x, y)
            .and_then(|index| self.screens().nth(index))
            .unwrap_or(&self.primary)
    }
}

impl MappedScreen {
    fn pixel(&self, point: NSPoint) -> (i32, i32) {
        let origin = self.top_left_points.origin;
        let x = self.pixel_origin.x + (point.x - origin.x) * self.scale;
        let y = self.pixel_origin.y + (point.y - origin.y) * self.scale;
        (x.round() as i32, y.round() as i32)
    }

    fn point(&self, x: i32, y: i32) -> NSPoint {
        let origin = self.top_left_points.origin;
        NSPoint::new(
            origin.x + (f64::from(x) - self.pixel_origin.x) / self.scale,
            origin.y + (f64::from(y) - self.pixel_origin.y) / self.scale,
        )
    }

    fn pixel_rect(&self) -> ScreenRect {
        let rect = self.top_left_points;
        let (left, top) = self.pixel(rect.origin);
        let (right, bottom) = self.pixel(NSPoint::new(
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        ));
        ScreenRect {
            left,
            top,
            right,
            bottom,
        }
    }

    fn holds(&self, point: NSPoint) -> bool {
        horizontal_span(&self.frame()).holds(point.x) && vertical_span(&self.frame()).holds(point.y)
    }

    fn distance_squared(&self, point: NSPoint) -> f64 {
        let dx = horizontal_span(&self.frame()).gap(point.x);
        let dy = vertical_span(&self.frame()).gap(point.y);
        dx * dx + dy * dy
    }

    fn frame(&self) -> ScreenFrame {
        ScreenFrame {
            frame: self.top_left_points,
            scale: self.scale,
        }
    }
}

impl Span {
    fn holds(self, value: f64) -> bool {
        (self.start..self.end).contains(&value)
    }

    fn gap(self, value: f64) -> f64 {
        if value < self.start {
            self.start - value
        } else if value >= self.end {
            value - self.end
        } else {
            0.0
        }
    }
}

fn frame_of(screen: &NSScreen) -> ScreenFrame {
    ScreenFrame {
        frame: screen.frame(),
        scale: screen.backingScaleFactor(),
    }
}

fn flip_rect(primary_height_points: f64, rect: NSRect) -> NSRect {
    let top = primary_height_points - (rect.origin.y + rect.size.height);
    NSRect::new(NSPoint::new(rect.origin.x, top), rect.size)
}

fn flip_frame(primary_height_points: f64, screen: ScreenFrame) -> ScreenFrame {
    ScreenFrame {
        frame: flip_rect(primary_height_points, screen.frame),
        scale: screen.scale,
    }
}

fn horizontal_span(screen: &ScreenFrame) -> Span {
    Span {
        start: screen.frame.origin.x,
        end: screen.frame.origin.x + screen.frame.size.width,
        scale: screen.scale,
    }
}

fn vertical_span(screen: &ScreenFrame) -> Span {
    Span {
        start: screen.frame.origin.y,
        end: screen.frame.origin.y + screen.frame.size.height,
        scale: screen.scale,
    }
}

fn pixel_offset(spans: &[Span], to_points: f64) -> f64 {
    let (low, high) = (to_points.min(0.0), to_points.max(0.0));
    let mut cuts = vec![low, high];
    for span in spans {
        cuts.extend([span.start, span.end]);
    }
    cuts.retain(|&cut| (low..=high).contains(&cut));
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let pixels: f64 = cuts
        .windows(2)
        .map(|pair| (pair[1] - pair[0]) * densest_scale(spans, (pair[0] + pair[1]) / 2.0))
        .sum();
    if to_points < 0.0 { -pixels } else { pixels }
}

fn densest_scale(spans: &[Span], points: f64) -> f64 {
    spans
        .iter()
        .filter(|span| span.holds(points))
        .map(|span| span.scale)
        .reduce(f64::max)
        .unwrap_or(GAP_SCALE)
}

#[cfg(test)]
pub(crate) mod tests;
