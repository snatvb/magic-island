use slint::platform::software_renderer::PremultipliedRgbaColor;

use super::canvas::Canvas;

pub const WINDOW_CORNER_RADIUS_LOGICAL: f32 = 12.0;
const SHADOW_OFFSET_LOGICAL: f32 = 8.0;
const SHADOW_SPREAD_LOGICAL: f32 = 24.0;
const SHADOW_OPACITY: f32 = 0.35;

#[derive(Clone, Copy)]
struct RoundedRect {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
}

impl RoundedRect {
    fn signed_distance(&self, x: f32, y: f32) -> f32 {
        let half_width = self.width / 2.0;
        let half_height = self.height / 2.0;
        let from_centre_x = (x - (self.left + half_width)).abs() - (half_width - self.radius);
        let from_centre_y = (y - (self.top + half_height)).abs() - (half_height - self.radius);
        let outside = from_centre_x.max(0.0).hypot(from_centre_y.max(0.0));
        let inside = from_centre_x.max(from_centre_y).min(0.0);
        outside + inside - self.radius
    }

    fn coverage(&self, x: f32, y: f32) -> f32 {
        (0.5 - self.signed_distance(x, y)).clamp(0.0, 1.0)
    }
}

pub fn round_corners(window: &mut Canvas, scale: f32) {
    let shape = RoundedRect {
        left: 0.0,
        top: 0.0,
        width: window.width as f32,
        height: window.height as f32,
        radius: WINDOW_CORNER_RADIUS_LOGICAL * scale,
    };
    for y in 0..window.height {
        for x in 0..window.width {
            let coverage = shape.coverage(x as f32 + 0.5, y as f32 + 0.5);
            let pixel = scaled(window.pixel(x, y), coverage);
            window.set_pixel(x, y, pixel);
        }
    }
}

pub fn cast_shadow(background: &mut Canvas, window: &Canvas, left: u32, top: u32, scale: f32) {
    let shape = RoundedRect {
        left: left as f32,
        top: top as f32 + SHADOW_OFFSET_LOGICAL * scale,
        width: window.width as f32,
        height: window.height as f32,
        radius: WINDOW_CORNER_RADIUS_LOGICAL * scale,
    };
    let spread = SHADOW_SPREAD_LOGICAL * scale;
    for y in 0..background.height {
        for x in 0..background.width {
            let distance = shape.signed_distance(x as f32 + 0.5, y as f32 + 0.5);
            let strength = SHADOW_OPACITY * (1.0 - smoothstep(distance / spread));
            let pixel = darkened(background.pixel(x, y), strength);
            background.set_pixel(x, y, pixel);
        }
    }
}

fn smoothstep(value: f32) -> f32 {
    let t = value.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn scaled(pixel: PremultipliedRgbaColor, factor: f32) -> PremultipliedRgbaColor {
    let channel = |value: u8| (f32::from(value) * factor).round() as u8;
    PremultipliedRgbaColor {
        red: channel(pixel.red),
        green: channel(pixel.green),
        blue: channel(pixel.blue),
        alpha: channel(pixel.alpha),
    }
}

fn darkened(pixel: PremultipliedRgbaColor, strength: f32) -> PremultipliedRgbaColor {
    let keep = 1.0 - strength;
    let channel = |value: u8| (f32::from(value) * keep).round() as u8;
    PremultipliedRgbaColor {
        red: channel(pixel.red),
        green: channel(pixel.green),
        blue: channel(pixel.blue),
        alpha: pixel.alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels(pixel: PremultipliedRgbaColor) -> [u8; 4] {
        [pixel.red, pixel.green, pixel.blue, pixel.alpha]
    }

    #[test]
    fn rounded_corner_is_transparent_and_centre_stays_window() {
        let red = PremultipliedRgbaColor {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255,
        };
        let mut window = Canvas::transparent(200, 200);
        for y in 0..window.height {
            for x in 0..window.width {
                window.set_pixel(x, y, red);
            }
        }
        round_corners(&mut window, 1.0);
        assert_eq!(channels(window.pixel(1, 1)), [0, 0, 0, 0]);
        assert_eq!(channels(window.pixel(100, 100)), channels(red));
    }
}
