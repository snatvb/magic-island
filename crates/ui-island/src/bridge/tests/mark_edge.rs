use super::time_mark::time_mark_view;
use super::*;

const GREEN_TONE: i32 = 3;
const USED_PERCENT: f64 = 50.0;
const TIME_LEFT_PERCENT: f64 = 25.0;
const RING_HALF_WIDTH: f32 = 0.5;
const TANGENT_WINDOW: f32 = 3.0;
const LIGHT_HALF_WIDTH: f32 = 1.0;
const EDGE_HALF_WIDTH: f32 = 2.0;
const ARC_MIN: u8 = 100;
const DARK_EDGE_MAX: u8 = 0x80;

const MARK_RINGS: [(&str, bool, f32); 3] = [
    ("outer ring alone", false, 7.5),
    ("outer ring beside the inner", true, 9.5),
    ("inner ring", true, 5.5),
];

struct Neighbour {
    offset: f32,
    marked: slint::Rgb8Pixel,
    bare: slint::Rgb8Pixel,
}

fn is_light(pixel: slint::Rgb8Pixel) -> bool {
    pixel.r > 200 && pixel.g > 200 && pixel.b > 200
}

fn is_arc(pixel: slint::Rgb8Pixel) -> bool {
    pixel.r.max(pixel.g).max(pixel.b) > ARC_MIN
}

fn is_dark(pixel: slint::Rgb8Pixel) -> bool {
    pixel.r.max(pixel.g).max(pixel.b) <= DARK_EDGE_MAX
}

fn tangential_offset(sample: &RingSample, point: &RingPoint, angle: f32) -> f32 {
    let (cx, cy) = sample.centre;
    let dx = point.x as f32 + 0.5 - cx;
    let dy = point.y as f32 + 0.5 - cy;
    let (sin, cos) = angle.to_radians().sin_cos();
    dx * cos + dy * sin
}

fn neighbours(
    marked: &RingSample,
    bare: &RingSample,
    angle: f32,
    ring_radius: f32,
) -> Vec<Neighbour> {
    marked
        .points()
        .iter()
        .filter(|point| (point.radius - ring_radius).abs() <= RING_HALF_WIDTH)
        .filter_map(|point| {
            let offset = tangential_offset(marked, point, angle);
            (offset.abs() <= TANGENT_WINDOW).then(|| Neighbour {
                offset,
                marked: marked.at(point),
                bare: bare.at(point),
            })
        })
        .collect()
}

fn is_dark_edge(neighbour: &Neighbour) -> bool {
    is_arc(neighbour.bare) && is_dark(neighbour.marked)
}

fn has_dark_edge_beyond(neighbours: &[Neighbour], side: f32) -> bool {
    neighbours.iter().any(|neighbour| {
        let beyond = neighbour.offset * side;
        beyond > LIGHT_HALF_WIDTH && beyond < EDGE_HALF_WIDTH && is_dark_edge(neighbour)
    })
}

#[test]
fn the_time_mark_has_a_dark_edge_beside_its_light_line() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let angle = ((100.0 - TIME_LEFT_PERCENT) / 100.0 * 360.0) as f32;
    for scale in [1.0f32, 1.25, 1.5] {
        for (name, has_inner, ring_radius) in MARK_RINGS {
            let marked_view =
                time_mark_view(USED_PERCENT, TIME_LEFT_PERCENT, has_inner, TimeMark::On);
            let bare_view =
                time_mark_view(USED_PERCENT, TIME_LEFT_PERCENT, has_inner, TimeMark::Off);
            let marked = ring_sample(&island, &marked_view, scale, GREEN_TONE);
            let bare = ring_sample(&island, &bare_view, scale, GREEN_TONE);
            let beside = neighbours(&marked, &bare, angle, ring_radius);
            let light_drawn = beside.iter().any(|neighbour| {
                neighbour.offset.abs() < LIGHT_HALF_WIDTH && is_light(neighbour.marked)
            });
            let (dark_left, dark_right) = (
                has_dark_edge_beyond(&beside, -1.0),
                has_dark_edge_beyond(&beside, 1.0),
            );
            assert!(
                light_drawn && dark_left && dark_right,
                "the time mark on the green arc must have a dark edge on both sides of its light line \
                 ({name}, scale {scale}): light {light_drawn}, dark left {dark_left}, dark right {dark_right}"
            );
        }
    }
}
