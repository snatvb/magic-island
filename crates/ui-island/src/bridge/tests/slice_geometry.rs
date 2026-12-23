use super::*;
use std::f64::consts::PI;

#[derive(Debug)]
enum Op {
    Move(f64, f64),
    Line(f64, f64),
    Arc {
        radius: f64,
        large: bool,
        sweep: bool,
        to: (f64, f64),
    },
    Close,
}

fn parse_ops(commands: &str) -> Vec<Op> {
    let tokens: Vec<&str> = commands.split_whitespace().collect();
    let number = |index: usize| -> f64 {
        tokens[index]
            .parse()
            .unwrap_or_else(|_| panic!("bad number {:?} in {commands}", tokens[index]))
    };
    let mut ops = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        match tokens[index] {
            "M" => {
                ops.push(Op::Move(number(index + 1), number(index + 2)));
                index += 3;
            }
            "L" => {
                ops.push(Op::Line(number(index + 1), number(index + 2)));
                index += 3;
            }
            "A" => {
                assert_eq!(number(index + 1), number(index + 2), "{commands}");
                assert_eq!(number(index + 3), 0.0, "{commands}");
                ops.push(Op::Arc {
                    radius: number(index + 1),
                    large: tokens[index + 4] == "1",
                    sweep: tokens[index + 5] == "1",
                    to: (number(index + 6), number(index + 7)),
                });
                index += 8;
            }
            "Z" => {
                ops.push(Op::Close);
                index += 1;
            }
            other => panic!("unknown command {other} in {commands}"),
        }
    }
    ops
}

type Point = (f64, f64);

fn arc_points(
    from: Point,
    to: Point,
    radius: f64,
    large: bool,
    sweep: bool,
) -> Option<(Point, Vec<Point>)> {
    if from == to {
        return None;
    }
    let (x1p, y1p) = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let mut r = radius;
    let lambda = (x1p * x1p + y1p * y1p) / (r * r);
    if lambda > 1.0 {
        r *= lambda.sqrt();
    }
    let numerator = (r * r * r * r - r * r * y1p * y1p - r * r * x1p * x1p).max(0.0);
    let denominator = r * r * y1p * y1p + r * r * x1p * x1p;
    let sign = if large != sweep { 1.0 } else { -1.0 };
    let coef = sign * (numerator / denominator).sqrt();
    let centre = (
        coef * y1p + (from.0 + to.0) / 2.0,
        -coef * x1p + (from.1 + to.1) / 2.0,
    );
    let start = (from.1 - centre.1).atan2(from.0 - centre.0);
    let end = (to.1 - centre.1).atan2(to.0 - centre.0);
    let mut delta = end - start;
    if sweep && delta < 0.0 {
        delta += 2.0 * PI;
    }
    if !sweep && delta > 0.0 {
        delta -= 2.0 * PI;
    }
    let steps = 180;
    let points = (1..=steps)
        .map(|step| {
            let angle = start + delta * step as f64 / steps as f64;
            (centre.0 + r * angle.cos(), centre.1 + r * angle.sin())
        })
        .collect();
    Some((centre, points))
}

struct Traced {
    polygons: Vec<Vec<(f64, f64)>>,
    centres: Vec<(f64, f64)>,
    omitted_arcs: usize,
}

fn trace(commands: &str) -> Traced {
    let mut polygons: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut centres = Vec::new();
    let mut omitted_arcs = 0;
    let mut current: Vec<(f64, f64)> = Vec::new();
    for op in parse_ops(commands) {
        match op {
            Op::Move(x, y) => {
                if current.len() > 1 {
                    polygons.push(std::mem::take(&mut current));
                }
                current = vec![(x, y)];
            }
            Op::Line(x, y) => current.push((x, y)),
            Op::Arc {
                radius,
                large,
                sweep,
                to,
            } => {
                let from = *current.last().expect("arc after a point");
                match arc_points(from, to, radius, large, sweep) {
                    Some((centre, points)) => {
                        centres.push(centre);
                        current.extend(points);
                    }
                    None => {
                        omitted_arcs += 1;
                        current.push(to);
                    }
                }
            }
            Op::Close => polygons.push(std::mem::take(&mut current)),
        }
    }
    if current.len() > 1 {
        polygons.push(current);
    }
    Traced {
        polygons,
        centres,
        omitted_arcs,
    }
}

fn winding(polygons: &[Vec<(f64, f64)>], point: (f64, f64)) -> i32 {
    let mut total = 0;
    for polygon in polygons {
        for index in 0..polygon.len() {
            let a = polygon[index];
            let b = polygon[(index + 1) % polygon.len()];
            let cross = (b.0 - a.0) * (point.1 - a.1) - (point.0 - a.0) * (b.1 - a.1);
            if a.1 <= point.1 {
                if b.1 > point.1 && cross > 0.0 {
                    total += 1;
                }
            } else if b.1 <= point.1 && cross < 0.0 {
                total -= 1;
            }
        }
    }
    total
}

fn row_crossings(polygons: &[Vec<(f64, f64)>], y: f64) -> Vec<(f64, i32)> {
    let mut crossings = Vec::new();
    for polygon in polygons {
        for index in 0..polygon.len() {
            let a = polygon[index];
            let b = polygon[(index + 1) % polygon.len()];
            if (a.1 <= y) != (b.1 <= y) {
                let x = a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1);
                let direction = if b.1 > a.1 { 1 } else { -1 };
                crossings.push((x, direction));
            }
        }
    }
    crossings
}

fn filled_area(commands: &str) -> f64 {
    let traced = trace(commands);
    let step = 0.25;
    let mut count = 0usize;
    for iy in 0..160 {
        let crossings = row_crossings(&traced.polygons, (iy as f64 + 0.5) * step);
        for ix in 0..160 {
            let x = (ix as f64 + 0.5) * step;
            let winding: i32 = crossings
                .iter()
                .filter(|(edge_x, _)| *edge_x > x)
                .map(|(_, direction)| direction)
                .sum();
            if winding != 0 {
                count += 1;
            }
        }
    }
    count as f64 * step * step
}

fn polygon_area(commands: &str) -> f64 {
    trace(commands)
        .polygons
        .iter()
        .map(|polygon| {
            let mut twice = 0.0;
            for index in 0..polygon.len() {
                let a = polygon[index];
                let b = polygon[(index + 1) % polygon.len()];
                twice += a.0 * b.1 - b.0 * a.1;
            }
            (twice / 2.0).abs()
        })
        .sum()
}

const ANNULUS: f64 = PI * (20.0 * 20.0 - 13.0 * 13.0);
const GAP_AREA: f64 = 1.0 * (20.0 - 13.0);
const OUTER_HALF_GAP_DEGREES: f64 = 1.4325;
const INNER_HALF_GAP_DEGREES: f64 = 2.2042;

fn trimmed(sweep: f64, half_gap: f64) -> f64 {
    sweep - 2.0 * half_gap.min(sweep / 4.0)
}

fn radius_of(point: (f64, f64)) -> f64 {
    ((point.0 - 20.0).powi(2) + (point.1 - 20.0).powi(2)).sqrt()
}

fn model_slices_of(shares: &[(&str, f64)]) -> Vec<SliceView> {
    let snapshot = ring_snapshot(shares, &[("Claude", 1.0)]);
    rings(&snapshot, ShareRings::Money, SharePeriod::Week).model_slices
}

fn check_sector(commands: &str, expected_sweep: f64) {
    let ops = parse_ops(commands);
    let points: Vec<(f64, f64)> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Move(x, y) | Op::Line(x, y) => Some((*x, *y)),
            Op::Arc { to, .. } => Some(*to),
            Op::Close => None,
        })
        .collect();
    assert_eq!(points.len(), 4, "{commands}");
    for (point, radius) in points.iter().zip([20.0, 20.0, 13.0, 13.0]) {
        assert!(
            (radius_of(*point) - radius).abs() < 0.003,
            "{point:?} not on radius {radius}: {commands}"
        );
    }
    let flags: Vec<(bool, bool)> = ops
        .iter()
        .filter_map(|op| match op {
            Op::Arc { large, sweep, .. } => Some((*large, *sweep)),
            _ => None,
        })
        .collect();
    assert_eq!(
        flags,
        vec![
            (
                trimmed(expected_sweep, OUTER_HALF_GAP_DEGREES) > 180.0,
                true
            ),
            (
                trimmed(expected_sweep, INNER_HALF_GAP_DEGREES) > 180.0,
                false
            )
        ],
        "{commands}"
    );
    let traced = trace(commands);
    for centre in traced.centres.iter().filter(|_| expected_sweep >= 10.0) {
        assert!(
            (centre.0 - 20.0).abs() < 0.05 && (centre.1 - 20.0).abs() < 0.05,
            "arc centre {centre:?} is not the ring centre: {commands}"
        );
    }
}

#[test]
fn random_slices_lie_on_the_two_radii_with_right_flags_and_area() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for _ in 0..25 {
        let count = 2 + (next() % 7) as usize;
        let mut shares: Vec<(&str, f64)> = (0..count)
            .map(|index| (names[index], 0.5 + (next() % 10_000) as f64 / 100.0))
            .collect();
        shares.sort_by(|a, b| b.1.total_cmp(&a.1));
        let slices = model_slices_of(&shares);
        let shown: Vec<f64> = if shares.len() <= 4 {
            shares.iter().map(|share| share.1).collect()
        } else {
            let mut shown: Vec<f64> = shares.iter().take(3).map(|share| share.1).collect();
            shown.push(shares.iter().skip(3).map(|share| share.1).sum());
            shown
        };
        let total: f64 = shown.iter().sum();
        assert_eq!(slices.len(), shown.len());
        let mut start_angle: f64 = 0.0;
        for (slice, usd) in slices.iter().zip(&shown) {
            let sweep = usd / total * 360.0;
            check_sector(&slice.commands, sweep);
            let Some(Op::Move(x, y)) = parse_ops(&slice.commands).into_iter().next() else {
                panic!("no move: {}", slice.commands);
            };
            let drawn_from = start_angle + OUTER_HALF_GAP_DEGREES.min(sweep / 4.0);
            let expected_start = (
                20.0 + 20.0 * drawn_from.to_radians().sin(),
                20.0 - 20.0 * drawn_from.to_radians().cos(),
            );
            assert!(
                (x - expected_start.0).abs() < 0.003 && (y - expected_start.1).abs() < 0.003,
                "slice should start at {drawn_from:.2}° {expected_start:?}: {}",
                slice.commands
            );
            start_angle += sweep;
            let whole = ANNULUS * sweep / 360.0;
            let expected = (whole - GAP_AREA).max(whole / 2.0);
            let got = polygon_area(&slice.commands);
            assert!(
                (got - expected).abs() < 0.02 * expected + 0.8,
                "sector {sweep:.3}° area {got:.2} != {expected:.2}: {}",
                slice.commands
            );
        }
    }
}

#[test]
fn a_full_ring_leaves_the_centre_hollow_under_the_nonzero_rule() {
    let slices = model_slices_of(&[("opus", 5.0)]);
    assert_eq!(slices.len(), 1);
    let traced = trace(&slices[0].commands);
    assert_eq!(traced.omitted_arcs, 0);
    assert_eq!(winding(&traced.polygons, (20.0, 20.0)), 0, "centre filled");
    assert_ne!(winding(&traced.polygons, (20.0, 3.5)), 0, "ring top empty");
    assert_ne!(
        winding(&traced.polygons, (36.5, 20.0)),
        0,
        "ring right empty"
    );
    assert_eq!(winding(&traced.polygons, (0.5, 0.5)), 0, "corner filled");
    let area = filled_area(&slices[0].commands);
    assert!(
        (area - ANNULUS).abs() < 2.0,
        "full ring area {area} vs {ANNULUS}"
    );
}

#[test]
fn thin_slices_under_one_degree_keep_half_of_their_width() {
    for (big, small) in [(100.0, 0.5), (1000.0, 1.0), (1000.0, 0.1)] {
        let slices = model_slices_of(&[("big", big), ("small", small)]);
        let sweep = small / (big + small) * 360.0;
        check_sector(&slices[1].commands, sweep);
        let got = polygon_area(&slices[1].commands);
        let expected = ANNULUS * sweep / 360.0 / 2.0;
        assert!(
            (got - expected).abs() < 0.1 * expected + 0.01,
            "{sweep:.3}° slice area {got} != {expected}: {}",
            slices[1].commands
        );
        let big_area = polygon_area(&slices[0].commands);
        assert!(
            (big_area - (ANNULUS - 2.0 * expected - GAP_AREA)).abs() < 2.0,
            "big slice area {big_area}: {}",
            slices[0].commands
        );
    }
}

#[test]
fn a_dominant_model_next_to_a_fraction_of_a_cent_still_fills_the_ring() {
    let view = ring_snapshot(&[("opus", 845.20), ("haiku", 0.002)], &[("Claude", 1.0)]);
    let view = rings(&view, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 2);
    assert_eq!(view.model_legend[1].percent, "<1%");
    assert_eq!(view.model_slices.len(), 1);
    let big = &view.model_slices[0].commands;
    let traced = trace(big);
    let area = filled_area(big);
    assert_eq!(
        traced.omitted_arcs, 0,
        "the 99.9998% slice has arcs with equal end points: {big}"
    );
    assert!(
        (area - ANNULUS).abs() < 2.0,
        "the ring is empty: area {area} of {ANNULUS}"
    );
}

#[test]
fn a_share_too_small_to_draw_is_left_out_of_the_slices_but_stays_in_the_legend() {
    let view = ring_snapshot(
        &[("opus", 845.20), ("sonnet", 0.30), ("haiku", 0.002)],
        &[("Claude", 1.0)],
    );
    let view = rings(&view, ShareRings::Money, SharePeriod::Week);
    assert_eq!(view.model_legend.len(), 3);
    assert_eq!(view.model_legend[2].percent, "<1%");
    assert_eq!(view.model_slices.len(), 2);
    let total = 845.20 + 0.30 + 0.002;
    let big_sweep = 845.20 / total * 360.0;
    let mid_sweep = 0.30 / total * 360.0;
    check_sector(&view.model_slices[0].commands, big_sweep);
    check_sector(&view.model_slices[1].commands, mid_sweep);
    for slice in &view.model_slices {
        assert_eq!(trace(&slice.commands).omitted_arcs, 0, "{}", slice.commands);
    }
    let big_area = polygon_area(&view.model_slices[0].commands);
    let big_expected = ANNULUS * big_sweep / 360.0 - GAP_AREA;
    assert!(
        (big_area - big_expected).abs() < 0.02 * big_expected + 0.5,
        "dominant slice area {big_area} != {big_expected}"
    );
}
