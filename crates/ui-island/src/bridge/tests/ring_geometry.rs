use super::ring_render::limits_of;
use super::*;

const TRACK_R: f32 = 44.0;
const OVERFLOW_LIMIT: usize = 16;
const UNCOVERED_LIMIT: usize = 20;

fn arc_cover(arc: &RingSample, track: &RingSample, point: &RingPoint, ink_red: u8) -> f32 {
    let base = f32::from(track.at(point).r);
    ((f32::from(arc.at(point).r) - base) / (f32::from(ink_red) - base)).clamp(0.0, 1.0)
}

fn track_cover(track: &RingSample, point: &RingPoint) -> f32 {
    (f32::from(track.at(point).r) / TRACK_R).min(1.0)
}

fn arc_fit(arc: &RingSample, track: &RingSample, band: (f32, f32), ink_red: u8) -> (usize, usize) {
    let (mut overflow, mut uncovered) = (0, 0);
    for point in arc.points() {
        if point.radius < band.0 - 1.0 || point.radius >= band.1 + 1.0 {
            continue;
        }
        if point.angle <= 105.0 || point.angle >= 345.0 {
            continue;
        }
        let a = arc_cover(arc, track, &point, ink_red);
        let t = track_cover(track, &point);
        if a > 0.1 && t < 0.02 {
            overflow += 1;
        }
        if point.radius >= band.0 && point.radius < band.1 && t > 0.98 && a < 0.9 {
            uncovered += 1;
        }
    }
    (overflow, uncovered)
}

#[test]
fn arcs_stay_on_their_tracks_at_every_window_scale() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut report = Vec::new();
    for scale in [1.0f32, 1.25, 1.5] {
        let both_tracks = ring_sample(
            &island,
            &idle_view(LimitRingMode::Both, LimitRings::default()),
            scale,
            0,
        );
        let both_arcs = ring_sample(
            &island,
            &idle_view(LimitRingMode::Both, limits_of(Some(25.0), Some(25.0))),
            scale,
            2,
        );
        let single_tracks = ring_sample(
            &island,
            &idle_view(LimitRingMode::Fuller, LimitRings::default()),
            scale,
            0,
        );
        let single_arc = ring_sample(
            &island,
            &idle_view(LimitRingMode::Fuller, limits_of(Some(25.0), None)),
            scale,
            2,
        );
        for (label, arc, track, band, ink_red) in [
            ("outer", &both_arcs, &both_tracks, (8.0, 11.0), 255),
            ("inner", &both_arcs, &both_tracks, (4.0, 7.0), 173),
            ("single", &single_arc, &single_tracks, (6.0, 9.0), 255),
        ] {
            let (overflow, uncovered) = arc_fit(arc, track, band, ink_red);
            report.push((scale, label, overflow, uncovered));
        }
    }
    assert!(
        report
            .iter()
            .all(|(_, _, overflow, uncovered)| *overflow <= OVERFLOW_LIMIT
                && *uncovered <= UNCOVERED_LIMIT),
        "arcs left their tracks (scale, ring, overflow, uncovered): {report:?}"
    );
}

#[test]
fn a_ring_past_its_threshold_draws_exactly_like_a_full_ring() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let both = idle_view(LimitRingMode::Both, LimitRings::default());
    let single = idle_view(LimitRingMode::Fuller, LimitRings::default());
    let mut mismatched = Vec::new();
    for scale in [1.0f32, 1.25, 1.5] {
        for (label, outer, inner) in [
            ("outer", Some(95.0f32), None),
            ("inner", None, Some(91.4f32)),
        ] {
            let near = ring_box_pixels(&island, &both, scale, outer, inner);
            let full = ring_box_pixels(
                &island,
                &both,
                scale,
                outer.map(|_| 100.0),
                inner.map(|_| 100.0),
            );
            if near != full {
                let diffs = near.iter().zip(&full).filter(|(a, b)| a != b).count();
                mismatched.push(format!("{label} at {scale}: {diffs} differing pixels"));
            }
        }
        let near = ring_box_pixels(&island, &single, scale, Some(93.7), None);
        let full = ring_box_pixels(&island, &single, scale, Some(100.0), None);
        if near != full {
            mismatched.push(format!("single at {scale}"));
        }
    }
    assert!(
        mismatched.is_empty(),
        "near-full rings unlike full ones: {mismatched:?}"
    );
}

#[test]
fn a_full_outer_ring_never_covers_the_spinner() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let sample = draw_ring(
        &island,
        &idle_view(LimitRingMode::Both, LimitRings::default()),
        1.0,
        Some(100.0),
        None,
        2,
        true,
    );
    let red = sample
        .points()
        .iter()
        .filter(|point| point.radius >= 8.0 && point.radius < 11.0)
        .filter(|point| {
            let pixel = sample.at(point);
            pixel.r > 200 && pixel.g < 120
        })
        .count();
    assert_eq!(red, 0, "the full ring was drawn over the spinner");
}

#[test]
fn the_off_island_is_narrower_than_the_fuller_island_by_the_ring_box_and_its_padding() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(0.0) },
        LimitRings {
            five_hour: Some(ring(60.0)),
            week: None,
            fuller: Some(ring(60.0)),
        },
    );
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    let with_ring = island.get_island_width();
    show_collapsed(
        &island,
        &collapsed_view(
            &snapshot,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    let without_ring = island.get_island_width();
    assert_eq!(
        with_ring - without_ring,
        18.0 + 8.0,
        "the Off island must lose exactly the ring box and its left padding"
    );
}

#[test]
fn unknown_limits_keep_the_ring_slot_in_every_mode_but_off() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let unknown = snapshot(Collapsed::Idle { usd: Some(0.0) }, LimitRings::default());
    show_collapsed(
        &island,
        &collapsed_view(
            &unknown,
            LimitRingMode::Off,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        ),
    );
    magic_island_ui_kit::test_platform::render_last_window(640, 200);
    let off = island.get_island_width();
    for mode in [
        LimitRingMode::Both,
        LimitRingMode::FiveHour,
        LimitRingMode::Week,
        LimitRingMode::Fuller,
    ] {
        let view = collapsed_view(
            &unknown,
            mode,
            OuterRing::FiveHour,
            true,
            IslandSpeedMode::Throughput,
            TimeMark::On,
        );
        assert!(
            view.ring_visible,
            "{mode:?} hides the ring while limits are unknown"
        );
        show_collapsed(&island, &view);
        magic_island_ui_kit::test_platform::render_last_window(640, 200);
        assert!(
            island.get_island_width() > off,
            "{mode:?} island is as narrow as Off while limits are unknown"
        );
        assert!(!island.get_ring_known());
    }
}
