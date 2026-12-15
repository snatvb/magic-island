use super::*;

pub(super) fn time_mark_view(
    used: f64,
    time_left: f64,
    has_inner: bool,
    mark: TimeMark,
) -> CollapsedView {
    let mut five = ring(used);
    five.time_left_percent = time_left;
    let rings = if has_inner {
        let mut week = week_ring(used);
        week.time_left_percent = time_left;
        LimitRings {
            five_hour: Some(five.clone()),
            week: Some(week),
            fuller: Some(five),
        }
    } else {
        LimitRings {
            five_hour: None,
            week: None,
            fuller: Some(five),
        }
    };
    collapsed_view(
        &snapshot(Collapsed::Idle { usd: Some(1.0) }, rings),
        if has_inner {
            LimitRingMode::Both
        } else {
            LimitRingMode::Fuller
        },
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        mark,
    )
}

fn mark_peak_diff(used: f64, time_left: f64, tone: i32, has_inner: bool, scale: f32) -> i32 {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = |mark: TimeMark| time_mark_view(used, time_left, has_inner, mark);
    let marked = ring_sample(&island, &view(TimeMark::On), scale, tone);
    let bare = ring_sample(&island, &view(TimeMark::Off), scale, tone);
    let angle = (100.0 - time_left) as f32 / 100.0 * 360.0;
    let (low, high) = if has_inner { (4.0, 6.0) } else { (6.5, 8.5) };
    marked
        .points()
        .iter()
        .filter(|point| {
            point.radius >= low && point.radius < high && angle_distance(point.angle, angle) <= 6.0
        })
        .map(|point| {
            let a = marked.at(point);
            let b = bare.at(point);
            (i32::from(a.r) - i32::from(b.r))
                .abs()
                .max((i32::from(a.g) - i32::from(b.g)).abs())
                .max((i32::from(a.b) - i32::from(b.b)).abs())
        })
        .max()
        .unwrap_or(0)
}

#[test]
fn the_time_mark_stays_visible_wherever_it_sits_on_the_track() {
    for scale in [1.0f32, 1.25, 1.5] {
        for tone in [1, 2, 3, 4] {
            for has_inner in [false, true] {
                for &(used, time_left) in &[
                    (80.0, 10.0),
                    (80.0, 20.0),
                    (80.0, 21.0),
                    (80.0, 22.0),
                    (80.0, 23.0),
                    (80.0, 24.0),
                    (80.0, 25.0),
                    (80.0, 30.0),
                    (60.0, 40.0),
                    (60.0, 45.0),
                    (60.0, 97.0),
                    (60.0, 98.0),
                    (60.0, 99.0),
                    (100.0, 1.0),
                    (100.0, 3.0),
                    (100.0, 5.0),
                    (0.0, 50.0),
                ] {
                    let peak = mark_peak_diff(used, time_left, tone, has_inner, scale);
                    assert!(
                        peak >= 100,
                        "the mark over used {used} time left {time_left} at tone {tone} \
                         on the {} ring at scale {scale} differs from what is under it \
                         by only {peak} levels",
                        if has_inner { "inner" } else { "outer" },
                    );
                }
            }
        }
    }
}

#[test]
fn the_time_mark_draws_a_white_tick_only_at_the_time_left_angle() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    for scale in [1.0f32, 1.25, 1.5] {
        for (time_left, angle) in [(75.0, 90.0), (60.0, 144.0), (25.0, 270.0)] {
            let sample = ring_sample(&island, &ring_mark_view(time_left), scale, 1);
            let angles = white_ring_angles(&sample);
            assert!(
                angles
                    .iter()
                    .any(|found| angle_distance(*found, angle) <= 12.0),
                "no white tick near {angle} degrees (time left {time_left}%, scale {scale}): {angles:?}"
            );
            let strays: Vec<f32> = angles
                .iter()
                .filter(|found| angle_distance(**found, angle) > 12.0)
                .copied()
                .collect();
            assert!(
                strays.is_empty(),
                "white pixels away from the mark at {angle} degrees (scale {scale}): {strays:?}"
            );
        }
        let mut five = ring(50.0);
        five.time_left_percent = 25.0;
        let off = collapsed_view(
            &snapshot(
                Collapsed::Idle { usd: Some(1.0) },
                LimitRings {
                    five_hour: None,
                    week: None,
                    fuller: Some(five),
                },
            ),
            LimitRingMode::Fuller,
            OuterRing::FiveHour,
            false,
            IslandSpeedMode::Throughput,
            TimeMark::Off,
        );
        let sample = ring_sample(&island, &off, 1.0, 1);
        assert!(
            white_ring_angles(&sample).is_empty(),
            "the mark stayed in the island with the switch off"
        );
    }
}

#[test]
fn the_time_mark_is_out_while_the_ring_is_refreshing() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let view = mark_render_view(LimitRingMode::Both);
    for refreshing in [false, true] {
        island
            .window()
            .dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 1.0 });
        show_collapsed(&island, &view);
        island.set_ring_tone(1);
        island.set_ring_inner_tone(1);
        island.set_ring_refreshing(refreshing);
        let sample = render_ring(&island, &view, 1.0);
        let inner_ticks: Vec<f32> = sample
            .points()
            .iter()
            .filter(|point| {
                let pixel = sample.at(point);
                point.radius >= 4.2 && point.radius < 5.6 && pixel.r > 150 && pixel.b > 100
            })
            .map(|point| point.angle)
            .collect();
        if refreshing {
            island.set_ring_inner_mark_known(false);
            let unmarked = render_ring(&island, &view, 1.0);
            assert_eq!(
                sample.pixels, unmarked.pixels,
                "the inner tick stayed on the ring while refreshing"
            );
        } else {
            assert!(
                inner_ticks
                    .iter()
                    .any(|found| angle_distance(*found, 36.0) <= 12.0),
                "no inner tick near 36 degrees (week time left 90%): {inner_ticks:?}"
            );
        }
    }
}

#[test]
fn the_ring_view_carries_the_time_mark_and_hides_it_when_time_is_unknown() {
    let mut five = ring(60.0);
    five.time_left_percent = 62.5;
    assert_eq!(
        ring_marked(&five),
        RingView {
            left_percent: 40.0,
            tone: RingTone::OverPace,
            mark_percent: Some(62.5),
        }
    );
    assert_eq!(ring_marked(&ring(60.0)).mark_percent, None);
    let mut spent_time = ring(60.0);
    spent_time.time_left_percent = 0.0;
    assert_eq!(ring_marked(&spent_time).mark_percent, Some(0.0));
    let mut broken = ring(60.0);
    broken.time_left_percent = f64::NAN;
    assert_eq!(ring_marked(&broken).mark_percent, None);
}

#[test]
fn the_time_mark_switch_clears_the_marks_of_both_ring_sides() {
    let mut five = ring(60.0);
    five.time_left_percent = 25.0;
    let mut week = week_ring(20.0);
    week.time_left_percent = 40.0;
    let snapshot = snapshot(
        Collapsed::Idle { usd: Some(1.0) },
        LimitRings {
            five_hour: Some(five),
            week: Some(week),
            fuller: None,
        },
    );
    let on = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    assert_eq!(on.outer_ring.unwrap().mark_percent, Some(25.0));
    assert_eq!(on.inner_ring.unwrap().mark_percent, Some(40.0));
    let off = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::Off,
    );
    assert_eq!(off.outer_ring.unwrap().mark_percent, None);
    assert_eq!(off.inner_ring.unwrap().mark_percent, None);
    let tint = collapsed_view(
        &snapshot,
        LimitRingMode::Both,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::Tint,
    );
    assert_eq!(tint.outer_ring.unwrap().mark_percent, Some(25.0));
    assert_eq!(tint.inner_ring.unwrap().mark_percent, Some(40.0));
    assert!(on.mark_line, "On hides the mark line");
    assert!(!tint.mark_line, "Tint keeps the mark line");
}

#[test]
fn a_tint_keeps_the_overrun_wedge_without_the_mark_line() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let over_pace_tone = 4;
    let view = |mark: TimeMark| time_mark_view(80.0, 30.0, false, mark);
    let tint = ring_sample(&island, &view(TimeMark::Tint), 1.0, over_pace_tone);
    let bare = ring_sample(&island, &view(TimeMark::Off), 1.0, over_pace_tone);
    let wedge_angle = 270.0;
    let wedge_shift = tint
        .points()
        .iter()
        .filter(|point| {
            point.radius >= 6.5
                && point.radius < 8.5
                && angle_distance(point.angle, wedge_angle) <= 6.0
        })
        .map(|point| i32::from(tint.at(point).r) - i32::from(bare.at(point).r))
        .max()
        .unwrap_or(0);
    assert!(
        wedge_shift >= 50,
        "Tint drew no overrun wedge between the mark and the arc: red rose by {wedge_shift}"
    );
    assert!(
        white_ring_angles(&tint).is_empty(),
        "Tint still draws the white mark line"
    );
}

fn peak_blue_near(sample: &RingSample, angle: f32) -> u8 {
    sample
        .points()
        .iter()
        .filter(|point| {
            point.radius >= 6.5 && point.radius < 8.5 && angle_distance(point.angle, angle) <= 3.0
        })
        .map(|point| sample.at(point).b)
        .max()
        .unwrap_or(0)
}

#[test]
fn the_overrun_wedge_glows_in_the_overrun_colour_towards_the_time_mark() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    island
        .global::<crate::LimitInk>()
        .set_overrun(slint::Color::from_rgb_u8(0, 0, 255));
    let over_pace_tone = 4;
    let sample = ring_sample(
        &island,
        &time_mark_view(80.0, 30.0, false, TimeMark::Tint),
        1.0,
        over_pace_tone,
    );
    let at_mark = peak_blue_near(&sample, 259.0);
    let at_arc = peak_blue_near(&sample, 274.0);
    assert!(
        at_mark >= 180,
        "the wedge by the time mark is not in the overrun colour: blue {at_mark}"
    );
    assert!(
        i32::from(at_mark) - i32::from(at_arc) >= 25,
        "the wedge does not darken towards the arc: blue {at_mark} by the mark, {at_arc} by the arc"
    );
}

fn ring_mark_view(time_left: f64) -> CollapsedView {
    let mut five = ring(50.0);
    five.time_left_percent = time_left;
    collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(1.0) },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(five),
            },
        ),
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    )
}

fn white_ring_angles(sample: &RingSample) -> Vec<f32> {
    sample
        .points()
        .iter()
        .filter(|point| {
            let pixel = sample.at(point);
            point.radius >= 6.0 && point.radius < 9.0 && pixel.r > 150 && pixel.b > 100
        })
        .map(|point| point.angle)
        .collect()
}

fn angle_distance(from: f32, to: f32) -> f32 {
    (from - to).abs().min(360.0 - (from - to).abs())
}

fn is_soft_white_mark(pixel: slint::Rgb8Pixel) -> bool {
    pixel.r.abs_diff(0xf2) <= 8 && pixel.g.abs_diff(0xf2) <= 8 && pixel.b.abs_diff(0xf7) <= 8
}

#[test]
fn a_time_mark_inside_a_white_remaining_arc_is_drawn_in_soft_white() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut five = ring(20.0);
    five.time_left_percent = 25.0;
    let view = collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(1.0) },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(five),
            },
        ),
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    for scale in [1.0f32, 1.25, 1.5] {
        let sample = ring_sample(&island, &view, scale, 0);
        let band: Vec<RingPoint> = sample
            .points()
            .into_iter()
            .filter(|point| point.radius >= 6.5 && point.radius < 8.5)
            .collect();
        let lit = |pixel: slint::Rgb8Pixel| pixel.r.max(pixel.g) > 150;
        let mark_drawn = band
            .iter()
            .filter(|point| angle_distance(point.angle, 270.0) <= 4.0)
            .any(|point| is_soft_white_mark(sample.at(point)));
        let arc_around = [250.0, 290.0].iter().all(|angle| {
            band.iter()
                .filter(|point| angle_distance(point.angle, *angle) <= 3.0)
                .any(|point| lit(sample.at(point)))
        });
        assert!(
            mark_drawn && arc_around,
            "at an under pace the soft white mark must sit on the arc at 270 degrees (scale {scale}): mark {mark_drawn}, arc {arc_around}"
        );
    }
}

#[test]
fn a_time_mark_on_the_round_cap_of_a_white_arc_is_drawn_in_soft_white() {
    magic_island_ui_kit::test_platform::install();
    let island = IslandWindow::new().expect("island on the software platform");
    let mut five = ring(20.0);
    five.time_left_percent = 81.0;
    let view = collapsed_view(
        &snapshot(
            Collapsed::Idle { usd: Some(1.0) },
            LimitRings {
                five_hour: None,
                week: None,
                fuller: Some(five),
            },
        ),
        LimitRingMode::Fuller,
        OuterRing::FiveHour,
        false,
        IslandSpeedMode::Throughput,
        TimeMark::On,
    );
    for scale in [1.0f32, 1.5] {
        let sample = ring_sample(&island, &view, scale, 0);
        let mark_drawn = sample
            .points()
            .iter()
            .filter(|point| point.radius >= 6.5 && point.radius < 8.5)
            .filter(|point| angle_distance(point.angle, 68.4) <= 4.0)
            .any(|point| is_soft_white_mark(sample.at(point)));
        assert!(
            mark_drawn,
            "a mark just past the end of the white arc sits on its round cap and must be drawn soft white (scale {scale})"
        );
    }
}
