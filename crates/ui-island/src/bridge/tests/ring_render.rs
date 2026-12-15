use super::*;
use magic_island_settings::{DEFAULT_LIMIT_COLORS, LimitColors, RingStyle, limit_palette};
use magic_island_shared::color::Rgb;

pub(super) fn limits_of(five: Option<f64>, week: Option<f64>) -> LimitRings {
    let five = five.map(ring);
    let week = week.map(week_ring);
    let fuller = match (&five, &week) {
        (Some(a), Some(b)) if b.used_percent > a.used_percent => Some(b.clone()),
        (Some(a), _) => Some(a.clone()),
        (None, other) => other.clone(),
    };
    LimitRings {
        five_hour: five,
        week,
        fuller,
    }
}

fn ring_box(island: &IslandWindow, has_inner: bool) -> (usize, usize, usize) {
    let size = if has_inner { 22.0 } else { 18.0 };
    let centre_x = island.get_island_x() + island.get_island_width() - 10.0 - size / 2.0;
    let centre_y = island.get_island_y() + island.get_island_height() / 2.0;
    let left = (centre_x - size / 2.0 - 1.0).floor() as usize;
    let top = (centre_y - size / 2.0 - 1.0).floor() as usize;
    (left, top, size as usize + 2)
}

fn ring_box_hash(island: &IslandWindow, view: &CollapsedView) -> u64 {
    show_collapsed(island, view);
    island.set_ring_refreshing(false);
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let (left, top, span) = ring_box(island, view.has_inner);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for y in top..top + span {
        for x in left..left + span {
            let pixel = buffer[y * ISLAND_W as usize + x];
            for byte in [pixel.r, pixel.g, pixel.b] {
                hash ^= byte as u64;
                hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        }
    }
    hash
}

fn spinner_pixels_in_ring_box(island: &IslandWindow, has_inner: bool) -> usize {
    let buffer =
        magic_island_ui_kit::test_platform::render_last_window_to_buffer(ISLAND_W, ISLAND_H);
    let (left, top, span) = ring_box(island, has_inner);
    buffer
        .iter()
        .enumerate()
        .filter(|(index, pixel)| {
            let x = index % ISLAND_W as usize;
            let y = index / ISLAND_W as usize;
            x >= left
                && x < left + span
                && y >= top
                && y < top + span
                && pixel.r > 200
                && pixel.g > 200
                && pixel.b > 200
        })
        .count()
}

#[cfg(not(target_os = "macos"))]
const REVIEWED_RING_HASHES: [u64; 6] = [
    9581221551128512695,
    7900559581390480391,
    103765878657306444,
    11067685004495260054,
    296230036905863138,
    15387453942751356160,
];

#[cfg(target_os = "macos")]
const REVIEWED_RING_HASHES: [u64; 6] = [
    9581221551128512695,
    7900559581390480391,
    5613370663921420572,
    7253383432014609989,
    4824711115319134310,
    5092216983830981495,
];

const INNER_BAND: (f32, f32) = (4.0, 7.0);

fn inner_band_pixels(sample: &RingSample) -> Vec<slint::Rgb8Pixel> {
    sample
        .points()
        .iter()
        .filter(|point| point.radius >= INNER_BAND.0 && point.radius < INNER_BAND.1)
        .map(|point| sample.at(point))
        .collect()
}

fn is_overrun_red(pixel: slint::Rgb8Pixel) -> bool {
    let at_most_two_fifths_of_red = |channel: u8| u16::from(channel) * 5 <= u16::from(pixel.r) * 2;
    pixel.r >= 90 && at_most_two_fifths_of_red(pixel.g) && at_most_two_fifths_of_red(pixel.b)
}

fn count_overrun(sample: &RingSample, band: (f32, f32), from: f32, to: f32) -> usize {
    sample
        .points()
        .iter()
        .filter(|point| {
            point.radius >= band.0
                && point.radius < band.1
                && point.angle >= from
                && point.angle <= to
        })
        .filter(|point| is_overrun_red(sample.at(point)))
        .count()
}

fn band_pixels(sample: &RingSample, band: (f32, f32)) -> Vec<slint::Rgb8Pixel> {
    sample
        .points()
        .iter()
        .filter(|point| point.radius >= band.0 && point.radius < band.1)
        .map(|point| sample.at(point))
        .collect()
}

#[test]
fn the_ring_tones_map_to_the_slint_colour_slots() {
    assert_eq!(tone_index(RingTone::Calm), 0);
    assert_eq!(tone_index(RingTone::Warning), 1);
    assert_eq!(tone_index(RingTone::Danger), 2);
}

#[test]
fn the_island_rings_render_the_reviewed_pixels() {
    let island = crate::test_platform::island_in_bundled_font();
    let cases = [
        (
            "both 5h danger week calm",
            limits_of(Some(96.0), Some(30.0)),
            LimitRingMode::Both,
            OuterRing::FiveHour,
        ),
        (
            "both 5h calm week warning",
            limits_of(Some(20.0), Some(80.0)),
            LimitRingMode::Both,
            OuterRing::FiveHour,
        ),
        (
            "both swapped",
            limits_of(Some(20.0), Some(80.0)),
            LimitRingMode::Both,
            OuterRing::Week,
        ),
        (
            "both inner unknown",
            limits_of(Some(40.0), None),
            LimitRingMode::Both,
            OuterRing::FiveHour,
        ),
        (
            "fuller",
            limits_of(Some(40.0), Some(80.0)),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
        ),
        (
            "week",
            limits_of(Some(40.0), Some(10.0)),
            LimitRingMode::Week,
            OuterRing::FiveHour,
        ),
    ];
    let mut found = Vec::new();
    for (label, rings, mode, outer) in cases {
        let snapshot = snapshot(Collapsed::Idle { usd: Some(1.0) }, rings);
        let view = collapsed_view(
            &snapshot,
            mode,
            outer,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        found.push((label, ring_box_hash(&island, &view)));
    }
    eprintln!("k10 ring hashes: {found:?}");
    let changed: Vec<&str> = found
        .iter()
        .zip(REVIEWED_RING_HASHES)
        .filter(|(now, then)| now.1 != *then)
        .map(|(now, _)| now.0)
        .collect();
    assert!(
        changed.is_empty(),
        "the island ring render changed for {changed:?}"
    );
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(1.0) },
        limits_of(Some(40.0), Some(10.0)),
    );
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Both,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    island.set_ring_refreshing(true);
    let spinner = spinner_pixels_in_ring_box(&island, true);
    assert!(
        spinner > 0,
        "no spinner while refreshing with both limits known"
    );
}

#[test]
fn the_spinner_shows_while_the_first_limits_load() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let snapshot = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    for mode in [LimitRingMode::Both, LimitRingMode::Fuller] {
        show_collapsed(
            &island,
            &collapsed_view(
                &snapshot,
                mode,
                OuterRing::FiveHour,
                false,
                IslandSpeedMode::Throughput,
                TimeMark::On,
            ),
        );
        island.set_ring_refreshing(true);
        let found = spinner_pixels_in_ring_box(&island, mode == LimitRingMode::Both);
        assert!(
            found > 0,
            "no spinner while the first limits load in {mode:?}"
        );
    }
}

#[test]
fn the_inner_ring_spins_with_the_outer_one_while_the_limits_refresh() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = mark_render_view(LimitRingMode::Both);
    let fuller = draw_ring(&island, &view, 1.0, Some(60.0), Some(90.0), 0, true);
    let emptier = draw_ring(&island, &view, 1.0, Some(60.0), Some(20.0), 0, true);
    assert_eq!(
        inner_band_pixels(&fuller),
        inner_band_pixels(&emptier),
        "the inner ring showed its old limit while refreshing"
    );
    let spinner = inner_band_pixels(&fuller)
        .iter()
        .filter(|pixel| pixel.r > 200 && pixel.g > 200 && pixel.b > 200)
        .count();
    assert!(spinner > 0, "no spinner on the inner ring while refreshing");
}

#[test]
fn the_ring_wedges_the_overrun_between_the_mark_and_the_arc() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = mark_render_view(LimitRingMode::Both);
    let overrun = draw_ring(&island, &view, 1.0, Some(10.0), Some(40.0), 4, false);
    assert!(
        count_overrun(&overrun, (8.5, 10.5), 273.0, 321.0) >= 8,
        "no overrun band between the outer mark at 270 degrees and the arc end at 324 degrees"
    );
    assert!(
        count_overrun(&overrun, (4.2, 5.8), 41.0, 210.0) >= 10,
        "no overrun band between the inner mark at 36 degrees and the arc end at 216 degrees"
    );
    let on_pace = draw_ring(&island, &view, 1.0, Some(40.0), Some(95.0), 3, false);
    assert_eq!(
        count_overrun(&on_pace, (8.5, 10.5), 12.0, 200.0),
        0,
        "the band covered track the limit has not spent ahead of its mark"
    );
    let refreshing = draw_ring(&island, &view, 1.0, Some(10.0), Some(40.0), 4, true);
    assert_eq!(
        count_overrun(&refreshing, (8.5, 10.5), 273.0, 321.0),
        0,
        "the band stayed on the ring while it refreshes"
    );
    let unmarked = draw_ring(
        &island,
        &idle_view(LimitRingMode::Both, LimitRings::default()),
        1.0,
        Some(10.0),
        Some(40.0),
        4,
        false,
    );
    assert_eq!(
        count_overrun(&unmarked, (8.5, 10.5), 273.0, 321.0),
        0,
        "the band was drawn without a time mark"
    );
    let wide = draw_ring(&island, &view, 1.0, Some(95.0), Some(30.0), 4, false);
    assert!(
        count_overrun(&wide, (4.2, 5.8), 41.0, 245.0) >= 20,
        "the band over a quarter past its mark took the short way around"
    );
}

#[test]
fn the_inner_ring_darkens_the_risk_colours_of_warning_and_danger() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = idle_view(LimitRingMode::Both, LimitRings::default());
    let cases = [
        (1, (0xAD, 0x92, 0x07), (0xFF, 0xD6, 0x0A)),
        (2, (0xAD, 0x2F, 0x27), (0xFF, 0x45, 0x3A)),
    ];
    for (tone, deepened, plain) in cases {
        let sample = draw_ring(&island, &view, 1.0, Some(50.0), Some(50.0), tone, false);
        let inner = inner_band_pixels(&sample);
        assert!(
            inner.iter().any(|pixel| pixel.r.abs_diff(deepened.0) <= 8
                && pixel.g.abs_diff(deepened.1) <= 8
                && pixel.b.abs_diff(deepened.2) <= 8),
            "tone {tone} on the inner ring never reaches {deepened:?}"
        );
        assert!(
            inner.iter().all(|pixel| pixel.r <= 200),
            "tone {tone} still paints the inner ring with the plain outer colour {plain:?}"
        );
        let outer = band_pixels(&sample, (8.5, 10.5));
        assert!(
            outer.iter().any(|pixel| pixel.r.abs_diff(plain.0) <= 8
                && pixel.g.abs_diff(plain.1) <= 8
                && pixel.b.abs_diff(plain.2) <= 8),
            "tone {tone} on the outer ring is not the plain {plain:?}"
        );
    }
}

#[test]
fn a_custom_over_pace_colour_inks_the_ring_and_its_inner_one_is_the_deepened_one() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let colors = LimitColors {
        over_pace: Rgb::from_hex("#0A84FF").expect("a valid hex color"),
        ..DEFAULT_LIMIT_COLORS
    };
    crate::ring_palette::apply(&island, &limit_palette(RingStyle::Custom, Some(&colors)));
    let view = idle_view(LimitRingMode::Both, LimitRings::default());

    let sample = draw_ring(&island, &view, 1.0, Some(50.0), Some(50.0), 4, false);

    let plain = (0x0A, 0x84, 0xFF);
    let outer = band_pixels(&sample, (8.5, 10.5));
    assert!(
        outer.iter().any(|pixel| pixel.r.abs_diff(plain.0) <= 8
            && pixel.g.abs_diff(plain.1) <= 8
            && pixel.b.abs_diff(plain.2) <= 8),
        "the over-pace outer ring never reaches the custom {plain:?}"
    );
    let deepened = (0x07, 0x5A, 0xAD);
    let inner = inner_band_pixels(&sample);
    assert!(
        inner.iter().any(|pixel| pixel.r.abs_diff(deepened.0) <= 8
            && pixel.g.abs_diff(deepened.1) <= 8
            && pixel.b.abs_diff(deepened.2) <= 8),
        "the over-pace inner ring never reaches {deepened:?}, the custom colour deepened"
    );
}

#[test]
fn the_remaining_share_arc_is_drawn_with_round_caps() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island.set_loading(false);
    island.set_running(false);
    island.set_ring_visible(true);
    island.set_ring_known(true);
    island.set_ring_left(25.0);
    island.set_ring_tone(2);
    island.set_ring_has_inner(false);
    island.set_ring_inner_known(false);
    island.set_ring_refreshing(false);
    let buffer = magic_island_ui_kit::test_platform::render_last_window_to_buffer(640, 200);
    let centre_x = island.get_island_x() + island.get_island_width() - 10.0 - 9.0;
    let centre_y = island.get_island_y() + island.get_island_height() / 2.0;
    let pixel = |x: f32, y: f32| -> slint::Rgb8Pixel {
        buffer[y.floor() as usize * 640 + x.floor() as usize]
    };
    let past_the_arc_end = pixel(centre_x + 0.5, centre_y - 7.5);
    assert!(
        u16::from(past_the_arc_end.r) > u16::from(past_the_arc_end.g) + 32,
        "no round cap sticks past the arc end at ({}, {}): {past_the_arc_end:?}",
        centre_x + 0.5,
        centre_y - 7.5,
    );
    let at_the_centre = pixel(centre_x, centre_y);
    assert!(
        !(at_the_centre.r > 0x80 && at_the_centre.g < 0x80 && at_the_centre.b < 0x80),
        "the middle of the ring is painted red, so this is not a ring: {at_the_centre:?}"
    );
}
