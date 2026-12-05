use std::fs::File;
use std::io::BufWriter;
use std::path::Path;

use super::canvas::Canvas;

pub fn write_rgb(path: &Path, canvas: &Canvas) -> Result<(), png::EncodingError> {
    write(path, canvas, png::ColorType::Rgb, canvas.rgb_bytes())
}

pub fn write_rgba(path: &Path, canvas: &Canvas) -> Result<(), png::EncodingError> {
    write(path, canvas, png::ColorType::Rgba, canvas.rgba_bytes())
}

fn write(
    path: &Path,
    canvas: &Canvas,
    color: png::ColorType,
    bytes: Vec<u8>,
) -> Result<(), png::EncodingError> {
    let file = File::create(path)?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), canvas.width, canvas.height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fastest);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&bytes)?;
    writer.finish()
}
