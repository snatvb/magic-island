use slint::platform::software_renderer::PremultipliedRgbaColor;

use super::canvas::Canvas;

pub const SCENE_WIDTH: f32 = 960.0;
pub const SCENE_HEIGHT: f32 = 540.0;
pub const USAGE_SCENE_WIDTH: f32 = 1280.0;
pub const USAGE_SCENE_HEIGHT: f32 = 880.0;
pub const MENU_BAR_HEIGHT: f32 = 24.0;
pub const NOTCH_WIDTH: f32 = 180.0;
pub const NOTCH_HEIGHT: f32 = 32.0;
const NOTCH_RADIUS: f32 = 12.0;
const MENU_BAR_DARKENING: f32 = 0.55;
const GRADIENT_FROM: [f32; 3] = [42.0, 26.0, 168.0];
const GRADIENT_TO: [f32; 3] = [18.0, 8.0, 46.0];
const INK: [f32; 3] = [226.0, 226.0, 236.0];

#[derive(Clone, Copy)]
struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Clone, Copy)]
struct Disc {
    centre_x: f32,
    centre_y: f32,
    radius: f32,
}

impl Disc {
    fn contains(&self, x: f32, y: f32) -> bool {
        let (dx, dy) = (x - self.centre_x, y - self.centre_y);
        dx * dx + dy * dy <= self.radius * self.radius
    }
}

pub fn backdrop(logical_width: f32, logical_height: f32, scale: f32) -> Canvas {
    let width = (logical_width * scale).round() as u32;
    let height = (logical_height * scale).round() as u32;
    let mut canvas = Canvas::transparent(width, height);
    for y in 0..height {
        for x in 0..width {
            let logical_x = (x as f32 + 0.5) / scale;
            let logical_y = (y as f32 + 0.5) / scale;
            let colour = gradient(x, y, width, height);
            let chrome = paint_chrome(logical_x, logical_y, colour, logical_width);
            canvas.set_pixel(x, y, opaque(chrome));
        }
    }
    canvas
}

fn gradient(x: u32, y: u32, width: u32, height: u32) -> [f32; 3] {
    let t = (x as f32 / width as f32 + y as f32 / height as f32) / 2.0;
    std::array::from_fn(|channel| {
        GRADIENT_FROM[channel] + (GRADIENT_TO[channel] - GRADIENT_FROM[channel]) * t
    })
}

fn paint_chrome(x: f32, y: f32, colour: [f32; 3], logical_width: f32) -> [f32; 3] {
    if notch_covers(x, y, logical_width) {
        return [0.0; 3];
    }
    if y < MENU_BAR_HEIGHT && menu_bar_ink(x, y, logical_width) {
        return INK;
    }
    if y < MENU_BAR_HEIGHT {
        return colour.map(|channel| channel * (1.0 - MENU_BAR_DARKENING));
    }
    colour
}

fn menu_bar_ink(x: f32, y: f32, logical_width: f32) -> bool {
    let right = logical_width;
    let battery = Rect {
        left: right - 64.0,
        top: 8.5,
        right: right - 40.0,
        bottom: 15.5,
    };
    let battery_nub = Rect {
        left: right - 39.0,
        top: 10.5,
        right: right - 37.0,
        bottom: 13.5,
    };
    let dots = [
        Disc {
            centre_x: right - 86.0,
            centre_y: 12.0,
            radius: 3.5,
        },
        Disc {
            centre_x: right - 100.0,
            centre_y: 12.0,
            radius: 3.5,
        },
    ];
    let signal_bars = [
        Rect {
            left: right - 122.0,
            top: 13.0,
            right: right - 119.5,
            bottom: 15.5,
        },
        Rect {
            left: right - 117.0,
            top: 10.0,
            right: right - 114.5,
            bottom: 15.5,
        },
        Rect {
            left: right - 112.0,
            top: 7.0,
            right: right - 109.5,
            bottom: 15.5,
        },
    ];
    battery.contains(x, y)
        || battery_nub.contains(x, y)
        || dots.iter().any(|dot| dot.contains(x, y))
        || signal_bars.iter().any(|bar| bar.contains(x, y))
}

fn notch_left(logical_width: f32) -> f32 {
    (logical_width - NOTCH_WIDTH) / 2.0
}

fn notch_covers(x: f32, y: f32, logical_width: f32) -> bool {
    let left = notch_left(logical_width);
    let right = left + NOTCH_WIDTH;
    if !(left..right).contains(&x) || !(0.0..NOTCH_HEIGHT).contains(&y) {
        return false;
    }
    let straight_bottom = NOTCH_HEIGHT - NOTCH_RADIUS;
    if y <= straight_bottom {
        return true;
    }
    let left_centre = (left + NOTCH_RADIUS, straight_bottom);
    let right_centre = (right - NOTCH_RADIUS, straight_bottom);
    let centre = if x < left_centre.0 {
        left_centre
    } else if x > right_centre.0 {
        right_centre
    } else {
        return true;
    };
    Disc {
        centre_x: centre.0,
        centre_y: centre.1,
        radius: NOTCH_RADIUS,
    }
    .contains(x, y)
}

fn opaque(colour: [f32; 3]) -> PremultipliedRgbaColor {
    let channel = |value: f32| value.round().clamp(0.0, 255.0) as u8;
    PremultipliedRgbaColor {
        red: channel(colour[0]),
        green: channel(colour[1]),
        blue: channel(colour[2]),
        alpha: u8::MAX,
    }
}

pub fn centred_left(background_width: u32, content_width: u32) -> u32 {
    (background_width - content_width) / 2
}

pub fn under_notch(background: &mut Canvas, content: &Canvas, scale: f32) {
    let top = (NOTCH_HEIGHT * scale).round() as u32;
    let left = centred_left(background.width, content.width);
    background.place(content, left, top);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channels(pixel: PremultipliedRgbaColor) -> [u8; 4] {
        [pixel.red, pixel.green, pixel.blue, pixel.alpha]
    }

    #[test]
    fn island_centre_lands_on_the_image_centre() {
        let mut background = backdrop(SCENE_WIDTH, SCENE_HEIGHT, 1.0);
        let island_width = 200;
        let mut island = Canvas::transparent(island_width, 40);
        let marker = PremultipliedRgbaColor {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 255,
        };
        island.set_pixel(island_width / 2, 0, marker);
        under_notch(&mut background, &island, 1.0);
        let row = NOTCH_HEIGHT as u32;
        let marked: Vec<u32> = (0..background.width)
            .filter(|&x| channels(background.pixel(x, row)) == channels(marker))
            .collect();
        assert_eq!(marked, vec![background.width / 2]);
    }
}
