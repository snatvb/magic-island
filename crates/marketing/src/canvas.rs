use slint::platform::software_renderer::PremultipliedRgbaColor;

#[derive(Clone, Debug)]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<PremultipliedRgbaColor>,
}

impl Canvas {
    pub fn transparent(width: u32, height: u32) -> Canvas {
        Canvas {
            width,
            height,
            pixels: vec![PremultipliedRgbaColor::default(); (width * height) as usize],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> PremultipliedRgbaColor {
        self.pixels[(y * self.width + x) as usize]
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, color: PremultipliedRgbaColor) {
        let index = (y * self.width + x) as usize;
        self.pixels[index] = color;
    }

    pub fn place(&mut self, source: &Canvas, left: u32, top: u32) {
        let rows = source.height.min(self.height.saturating_sub(top));
        for y in 0..rows {
            for x in 0..source.width {
                let over = source.pixel(x, y);
                let under = self.pixel(left + x, top + y);
                self.set_pixel(left + x, top + y, over_color(over, under));
            }
        }
    }

    pub fn cropped_to_content(&self) -> Canvas {
        let Some((left, top, right, bottom)) = self.content_bounds() else {
            return Canvas::transparent(0, 0);
        };
        let width = right - left + 1;
        let height = bottom - top + 1;
        let mut cropped = Canvas::transparent(width, height);
        for y in 0..height {
            for x in 0..width {
                cropped.set_pixel(x, y, self.pixel(left + x, top + y));
            }
        }
        cropped
    }

    fn content_bounds(&self) -> Option<(u32, u32, u32, u32)> {
        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.pixel(x, y).alpha == 0 {
                    continue;
                }
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((left, top, right, bottom)) => {
                        (left.min(x), top.min(y), right.max(x), bottom.max(y))
                    }
                });
            }
        }
        bounds
    }

    pub fn rgb_bytes(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|pixel| [pixel.red, pixel.green, pixel.blue])
            .collect()
    }

    pub fn rgba_bytes(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|pixel| {
                let [red, green, blue] = unpremultiplied(pixel);
                [red, green, blue, pixel.alpha]
            })
            .collect()
    }
}

fn over_color(
    over: PremultipliedRgbaColor,
    under: PremultipliedRgbaColor,
) -> PremultipliedRgbaColor {
    let keep = u16::from(u8::MAX - over.alpha);
    let blend = |front: u8, back: u8| front + (u16::from(back) * keep / 255) as u8;
    PremultipliedRgbaColor {
        red: blend(over.red, under.red),
        green: blend(over.green, under.green),
        blue: blend(over.blue, under.blue),
        alpha: blend(over.alpha, under.alpha),
    }
}

fn unpremultiplied(pixel: &PremultipliedRgbaColor) -> [u8; 3] {
    if pixel.alpha == 0 {
        return [0, 0, 0];
    }
    let scale = |channel: u8| (u32::from(channel) * 255 / u32::from(pixel.alpha)).min(255) as u8;
    [scale(pixel.red), scale(pixel.green), scale(pixel.blue)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_past_the_bottom_edge_is_cut_there() {
        let white = PremultipliedRgbaColor {
            red: 255,
            green: 255,
            blue: 255,
            alpha: 255,
        };
        let picture = Canvas {
            width: 1,
            height: 3,
            pixels: vec![white; 3],
        };
        let mut scene = Canvas::transparent(1, 3);
        scene.place(&picture, 0, 1);
        let alphas: Vec<u8> = scene.pixels.iter().map(|pixel| pixel.alpha).collect();
        assert_eq!(alphas, [0, 255, 255]);
    }
}
