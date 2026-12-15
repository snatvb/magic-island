use super::speed_island::island_showing_speed;
use super::*;
use crate::presence_driver::presence_frame;
use magic_island_motion::spring::SpringValue;
use std::time::{Duration, Instant};

fn speed_slot_ink(island: &IslandWindow) -> usize {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let left = island.get_island_x().floor() as usize;
    let right = (island.get_island_x() + island.get_island_width()).ceil() as usize;
    let top = island.get_island_y().floor() as usize;
    let bottom = (island.get_island_y() + island.get_island_height()).ceil() as usize;
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            let x = index % ISLAND_W as usize;
            let y = index / ISLAND_W as usize;
            x >= left
                && x < right
                && y >= top
                && y < bottom
                && pixel.b > 80
                && i16::from(pixel.b) - i16::from(pixel.r) > 40
                && pixel.g > 60
        })
        .count()
}

fn presence_steps(from: f32, to: f32) -> Vec<f32> {
    let start = Instant::now();
    let mut motion = SpringValue::new(from);
    motion.retarget(to, start);
    let mut steps = Vec::new();
    let mut elapsed = Duration::ZERO;
    loop {
        let (value, moves) = presence_frame(&mut motion, start + elapsed);
        steps.push(value);
        if moves {
            elapsed += PRESENCE_SAMPLE;
        } else {
            return steps;
        }
    }
}

fn assert_no_jump(name: &str, series: &[f32]) {
    let total = (series[series.len() - 1] - series[0]).abs();
    let widest = series
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0, f32::max);
    assert!(
        total < 0.01 || widest <= total * 0.4,
        "{name} moved {widest} in one frame of a {total} change: {series:?}"
    );
}

const PRESENCE_SAMPLE: Duration = Duration::from_millis(50);

#[test]
fn a_speed_that_goes_away_fades_its_slot_over_several_frames() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let odometers = IslandOdometers::default();
    odometers.show_collapsed(&island, &running_view_showing("240 t/s"));
    island.set_running_presence(1.0);
    island.set_speed_presence(1.0);
    settle_island();
    let full = island.get_speed_slot_width();
    let ink_full = speed_slot_ink(&island);
    assert!(ink_full > 0, "the shown speed paints no digits in the slot");
    let mut gone = running_view_showing("240 t/s");
    gone.speed.clear();
    odometers.show_collapsed(&island, &gone);
    let mut widths = Vec::new();
    let mut opacities = Vec::new();
    let mut inks = Vec::new();
    for step in presence_steps(1.0, 0.0) {
        island.set_speed_presence(step);
        magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        widths.push(island.get_speed_slot_width());
        opacities.push(island.get_speed_slot_opacity());
        inks.push(speed_slot_ink(&island));
    }
    assert_eq!(widths.first().copied(), Some(full));
    assert_eq!(widths.last().copied(), Some(0.0), "the slot must end gone");
    let inside = widths
        .iter()
        .filter(|width| **width > 0.01 && **width < full - 0.01)
        .count();
    assert!(
        inside >= 3,
        "the slot collapsed in too few frames: {widths:?} of {full}"
    );
    let fall = widths
        .windows(2)
        .map(|pair| pair[0] - pair[1])
        .fold(0.0, f32::max);
    assert!(
        fall <= full * 0.6,
        "one frame closed {fall} of the {full} the slot held: {widths:?}"
    );
    assert!(
        opacities
            .iter()
            .any(|opacity| *opacity > 0.0 && *opacity < 1.0),
        "the slot never faded: {opacities:?}"
    );
    let peak_ink = inks.iter().copied().max().unwrap_or(0);
    assert!(
        peak_ink * 3 >= ink_full * 2,
        "the fading slot lost its last speed: the brightest frame painted \
         {peak_ink} of the {ink_full} lit pixels a shown speed costs"
    );
    assert_eq!(
        inks.last().copied(),
        Some(0),
        "the gone slot still paints digits"
    );
}

#[test]
fn a_speed_that_appears_grows_its_slot_over_several_frames() {
    let settled = island_showing_speed("240 t/s");
    let full = settled.get_island_width();
    let island = island_showing_speed("");
    let base = island.get_island_width();
    island.set_speed("240 t/s".into());
    let mut widths = Vec::new();
    for step in presence_steps(0.0, 1.0) {
        island.set_speed_presence(step);
        magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        widths.push(island.get_island_width());
    }
    assert!(
        (widths[0] - base).abs() < 0.01,
        "the slot opened a room at once: {widths:?} from {base}"
    );
    assert!(
        (widths[widths.len() - 1] - full).abs() < 0.01,
        "the settled island is not the width the speed costs: {} vs {full}",
        widths[widths.len() - 1]
    );
    let inside = widths
        .iter()
        .filter(|width| **width > base + 0.01 && **width < full - 0.01)
        .count();
    assert!(
        inside >= 3,
        "the slot appeared in too few frames: {widths:?} between {base} and {full}"
    );
}

#[test]
fn the_end_of_work_narrows_the_island_without_a_jump() {
    let island = island_showing_speed("240 t/s");
    island.set_running(false);
    island.set_speed("".into());
    let mut widths = Vec::new();
    let mut amounts = Vec::new();
    let mut rings = Vec::new();
    let mut words = Vec::new();
    for step in presence_steps(1.0, 0.0) {
        island.set_running_presence(step);
        island.set_speed_presence(step);
        magic_island_ui_kit::test_platform::render_last_window(ISLAND_W, ISLAND_H);
        widths.push(island.get_island_width());
        amounts.push(island.get_amount_x());
        rings.push(island.get_ring_x());
        words.push(island.get_speed_shown_text().to_string());
    }
    assert_no_jump("the island width", &widths);
    assert_no_jump("the amount", &amounts);
    assert_no_jump("the ring", &rings);
    assert!(
        words[..4].iter().all(|word| word == "⚡ 240 t/s"),
        "the speed went blank before the island finished narrowing: {words:?}"
    );
}
