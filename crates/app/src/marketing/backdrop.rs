use slint::platform::software_renderer::PremultipliedRgbaColor;

use super::canvas::Canvas;

pub const SCENE_WIDTH: f32 = 960.0;
pub const SCENE_HEIGHT: f32 = 540.0;
pub const USAGE_SCENE_WIDTH: f32 = 1280.0;
pub const USAGE_SCENE_HEIGHT: f32 = 880.0;
pub const ISLAND_TOP_LOGICAL: f32 = 32.0;
const GRADIENT_FROM: [f32; 3] = [42.0, 26.0, 168.0];
const GRADIENT_TO: [f32; 3] = [18.0, 8.0, 46.0];

pub fn backdrop(logical_width: f32, logical_height: f32, scale: f32) -> Canvas {
    let width = (logical_width * scale).round() as u32;
    let height = (logical_height * scale).round() as u32;
    let mut canvas = Canvas::transparent(width, height);
    for y in 0..height {
        for x in 0..width {
            canvas.set_pixel(x, y, opaque(gradient(x, y, width, height)));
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

pub fn place_island(background: &mut Canvas, island: &Canvas, scale: f32) {
    let top = (ISLAND_TOP_LOGICAL * scale).round() as u32;
    let left = centred_left(background.width, island.width);
    background.place(island, left, top);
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
        place_island(&mut background, &island, 1.0);
        let row = ISLAND_TOP_LOGICAL as u32;
        let marked: Vec<u32> = (0..background.width)
            .filter(|&x| channels(background.pixel(x, row)) == channels(marker))
            .collect();
        assert_eq!(marked, vec![background.width / 2]);
    }

    #[test]
    fn top_edge_is_plain_gradient_without_menu_bar_or_notch() {
        let background = backdrop(SCENE_WIDTH, SCENE_HEIGHT, 1.0);
        for y in 0..40 {
            for x in 0..background.width {
                let expected = opaque(gradient(x, y, background.width, background.height));
                assert_eq!(
                    channels(background.pixel(x, y)),
                    channels(expected),
                    "pixel ({x}, {y})"
                );
            }
        }
    }
}
