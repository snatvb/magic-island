use super::*;

fn at(t0: Instant, millis: u64) -> Instant {
    t0 + Duration::from_millis(millis)
}

fn approx(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.001, "{actual} vs {expected}");
}

fn collapsed(x: f32, y: f32, width: f32, height: f32) -> CollapsedRect {
    CollapsedRect {
        x,
        y,
        width,
        height,
    }
}

fn hovering_in(t0: Instant) -> HoverMotion {
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    motion
}

#[test]
fn fresh_collapsed_is_settled() {
    let motion = HoverMotion::new(Side::Collapsed);
    assert_eq!(motion.expansion(), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(motion.is_settled());
}

#[test]
fn fresh_expanded_is_settled() {
    let motion = HoverMotion::new(Side::Expanded);
    assert_eq!(motion.expansion(), 1.0);
    assert_eq!(motion.side(), Side::Expanded);
    assert!(motion.is_settled());
}

#[test]
fn pointer_alone_changes_nothing() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    assert_eq!(motion.expansion(), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(!motion.is_settled());
}

#[test]
fn entry_is_pending_before_delay() {
    let t0 = Instant::now();
    let mut motion = hovering_in(t0);
    assert_eq!(motion.advance(at(t0, 299)), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(!motion.is_settled());
}

#[test]
fn entry_starts_animation_when_due() {
    let t0 = Instant::now();
    let mut motion = hovering_in(t0);
    motion.advance(at(t0, 299));
    assert_eq!(motion.advance(at(t0, 300)), 0.0);
    assert_eq!(motion.side(), Side::Expanded);
    assert!(!motion.is_settled());
}

#[test]
fn entry_animation_follows_spring() {
    let t0 = Instant::now();
    let mut motion = hovering_in(t0);
    motion.advance(at(t0, 300));
    approx(motion.advance(at(t0, 400)), 0.76776);
    approx(motion.advance(at(t0, 500)), 1.09478);
    assert_eq!(motion.advance(at(t0, 900)), 1.0);
    assert!(motion.is_settled());
    assert_eq!(motion.expansion(), motion.advance(at(t0, 901)));
}

#[test]
fn entry_animation_runs_the_full_spring_before_settling() {
    let t0 = Instant::now();
    let mut motion = hovering_in(t0);
    motion.advance(at(t0, 300));
    let at_four_fifty = spring_progress(Duration::from_millis(450), Side::Expanded);
    let actual = motion.advance(at(t0, 750));
    assert!(
        (actual - at_four_fifty).abs() < 1e-6,
        "{actual} vs {at_four_fifty}"
    );
    assert_ne!(motion.advance(at(t0, 899)), 1.0);
}

#[test]
fn exit_settles_to_zero() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Expanded);
    motion.pointer(false, false, t0);
    assert_eq!(motion.advance(at(t0, 149)), 1.0);
    assert_eq!(motion.side(), Side::Expanded);
    assert_eq!(motion.advance(at(t0, 150)), 1.0);
    assert_eq!(motion.side(), Side::Collapsed);
    approx(motion.advance(at(t0, 250)), 0.31326);
    approx(motion.expansion(), 0.31326);
    assert_eq!(motion.advance(at(t0, 750)), 0.0);
    assert!(motion.is_settled());
}

#[test]
fn ctrl_over_collapsed_never_expands() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, true, t0);
    assert_eq!(motion.advance(at(t0, 150)), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(motion.is_settled());
    assert_eq!(motion.advance(at(t0, 1000)), 0.0);
    assert!(motion.is_settled());
}

#[test]
fn ctrl_over_expanded_collapses_it() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Expanded);
    motion.pointer(true, true, t0);
    motion.advance(at(t0, 150));
    assert_eq!(motion.side(), Side::Collapsed);
}

#[test]
fn quick_pass_never_animates() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    motion.pointer(false, false, at(t0, 100));
    assert_eq!(motion.advance(at(t0, 250)), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(motion.is_settled());
    assert_eq!(motion.advance(at(t0, 1000)), 0.0);
    assert!(motion.is_settled());
}

#[test]
fn later_wish_restarts_the_delay() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    motion.pointer(false, false, at(t0, 100));
    motion.pointer(true, false, at(t0, 200));
    assert_eq!(motion.advance(at(t0, 499)), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    motion.advance(at(t0, 500));
    assert_eq!(motion.side(), Side::Expanded);
}

#[test]
fn running_animation_applies_decision_at_end() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    motion.advance(at(t0, 300));
    motion.pointer(false, false, at(t0, 400));
    approx(
        motion.advance(at(t0, 550)),
        spring_progress(Duration::from_millis(250), Side::Expanded),
    );
    assert_eq!(motion.side(), Side::Expanded);
    assert!(!motion.is_settled());
    assert_eq!(motion.advance(at(t0, 900)), 1.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(!motion.is_settled());
    approx(motion.advance(at(t0, 1000)), 0.31326);
}

#[test]
fn wish_returning_before_end_keeps_side() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    motion.advance(at(t0, 300));
    motion.pointer(false, false, at(t0, 350));
    motion.pointer(true, false, at(t0, 400));
    assert_eq!(motion.advance(at(t0, 900)), 1.0);
    assert_eq!(motion.side(), Side::Expanded);
    assert!(motion.is_settled());
}

#[test]
fn earlier_now_saturates() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(true, false, t0);
    motion.advance(at(t0, 300));
    assert_eq!(motion.advance(at(t0, 200)), 0.0);
}

#[test]
fn advance_without_pointer_stays_settled() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    assert_eq!(motion.advance(at(t0, 10_000)), 0.0);
    assert!(motion.is_settled());
}

#[test]
fn outside_wish_on_collapsed_is_settled() {
    let t0 = Instant::now();
    let mut motion = HoverMotion::new(Side::Collapsed);
    motion.pointer(false, false, t0);
    assert_eq!(motion.advance(at(t0, 150)), 0.0);
    assert_eq!(motion.side(), Side::Collapsed);
    assert!(motion.is_settled());
}

#[test]
fn pointer_inside_matches_its_cases() {
    let cases = [
        (
            "inside at top left corner",
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (123, 8),
            true,
        ),
        (
            "inside at last pixel before edges",
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (268, 43),
            true,
        ),
        (
            "outside at right edge",
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (269, 8),
            false,
        ),
        (
            "outside before left edge",
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (122, 8),
            false,
        ),
        (
            "outside at bottom edge",
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (123, 44),
            false,
        ),
        (
            "outside above top edge",
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (123, 7),
            false,
        ),
        (
            "inside scaled at top left",
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (15, 0),
            true,
        ),
        (
            "outside scaled before left edge",
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (14, 0),
            false,
        ),
        (
            "inside scaled at last pixel",
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (164, 53),
            true,
        ),
        (
            "outside scaled at right edge",
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (165, 0),
            false,
        ),
        (
            "outside scaled at bottom edge",
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (15, 54),
            false,
        ),
        (
            "inside on monitor left of primary",
            (-1920, 8),
            collapsed(0.0, 0.0, 146.0, 36.0),
            1.0,
            (-1920, 8),
            true,
        ),
        (
            "outside left of monitor on secondary",
            (-1920, 8),
            collapsed(0.0, 0.0, 146.0, 36.0),
            1.0,
            (-1921, 8),
            false,
        ),
        (
            "zero width rect contains nothing",
            (0, 0),
            collapsed(10.0, 0.0, 0.0, 36.0),
            1.0,
            (10, 0),
            false,
        ),
        (
            "zero height rect contains nothing",
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 0.0),
            1.0,
            (10, 0),
            false,
        ),
    ];
    for (name, window_origin, rect, scale, cursor, inside) in cases {
        assert_eq!(
            pointer_inside(window_origin, rect, scale, cursor),
            inside,
            "{name}"
        );
    }
}
