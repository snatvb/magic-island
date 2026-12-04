use std::time::{Duration, Instant};

use crate::motion::Side;
use crate::motion::{SETTLE, spring_progress};

pub const ENTER_DELAY: Duration = Duration::from_millis(300);
pub const LEAVE_DELAY: Duration = Duration::from_millis(150);

pub struct HoverMotion {
    expansion: f32,
    side: Side,
    decision: Side,
    wish: Option<(Side, Instant)>,
    animation: Option<Animation>,
}

#[derive(Clone, Copy)]
struct Animation {
    from: f32,
    to: f32,
    start: Instant,
    toward: Side,
}

impl HoverMotion {
    pub fn new(side: Side) -> Self {
        HoverMotion {
            expansion: resting_expansion(side),
            side,
            decision: side,
            wish: None,
            animation: None,
        }
    }

    pub fn pointer(&mut self, inside: bool, ctrl: bool, now: Instant) {
        let wish = if inside && !ctrl {
            Side::Expanded
        } else {
            Side::Collapsed
        };
        let delay = match wish {
            Side::Expanded => ENTER_DELAY,
            Side::Collapsed => LEAVE_DELAY,
        };
        self.wish = Some((wish, now + delay));
    }

    pub fn advance(&mut self, now: Instant) -> f32 {
        self.promote_due_wish(now);
        self.run_animation(now);
        self.start_due_animation(now);
        self.expansion
    }

    pub fn expansion(&self) -> f32 {
        self.expansion
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn is_settled(&self) -> bool {
        self.wish.is_none() && self.animation.is_none()
    }

    fn promote_due_wish(&mut self, now: Instant) {
        if let Some((wish, due)) = self.wish
            && now >= due
        {
            self.decision = wish;
            self.wish = None;
        }
    }

    fn run_animation(&mut self, now: Instant) {
        let Some(animation) = self.animation else {
            return;
        };
        let elapsed = now.saturating_duration_since(animation.start);
        if elapsed >= SETTLE {
            self.expansion = animation.to;
            self.animation = None;
            return;
        }
        self.expansion = animation.from
            + (animation.to - animation.from) * spring_progress(elapsed, animation.toward);
    }

    fn start_due_animation(&mut self, now: Instant) {
        if self.animation.is_some() || self.decision == self.side {
            return;
        }
        self.animation = Some(Animation {
            from: self.expansion,
            to: resting_expansion(self.decision),
            start: now,
            toward: self.decision,
        });
        self.side = self.decision;
    }
}

fn resting_expansion(side: Side) -> f32 {
    match side {
        Side::Expanded => 1.0,
        Side::Collapsed => 0.0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollapsedRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn pointer_inside(
    window_origin: (i32, i32),
    collapsed: CollapsedRect,
    scale: f64,
    cursor: (i32, i32),
) -> bool {
    let left = window_origin.0 as f64 + collapsed.x as f64 * scale;
    let top = window_origin.1 as f64 + collapsed.y as f64 * scale;
    let right = left + collapsed.width as f64 * scale;
    let bottom = top + collapsed.height as f64 * scale;
    let x = f64::from(cursor.0);
    let y = f64::from(cursor.1);
    left <= x && x < right && top <= y && y < bottom
}

#[cfg(test)]
mod tests {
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
    fn inside_at_top_left_corner() {
        assert!(pointer_inside(
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (123, 8)
        ));
    }

    #[test]
    fn inside_at_last_pixel_before_edges() {
        assert!(pointer_inside(
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (268, 43)
        ));
    }

    #[test]
    fn outside_at_right_edge() {
        assert!(!pointer_inside(
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (269, 8)
        ));
    }

    #[test]
    fn outside_before_left_edge() {
        assert!(!pointer_inside(
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (122, 8)
        ));
    }

    #[test]
    fn outside_at_bottom_edge() {
        assert!(!pointer_inside(
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (123, 44)
        ));
    }

    #[test]
    fn outside_above_top_edge() {
        assert!(!pointer_inside(
            (100, 8),
            collapsed(23.0, 0.0, 146.0, 36.0),
            1.0,
            (123, 7)
        ));
    }

    #[test]
    fn inside_scaled_at_top_left() {
        assert!(pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (15, 0)
        ));
    }

    #[test]
    fn outside_scaled_before_left_edge() {
        assert!(!pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (14, 0)
        ));
    }

    #[test]
    fn inside_scaled_at_last_pixel() {
        assert!(pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (164, 53)
        ));
    }

    #[test]
    fn outside_scaled_at_right_edge() {
        assert!(!pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (165, 0)
        ));
    }

    #[test]
    fn outside_scaled_at_bottom_edge() {
        assert!(!pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 36.0),
            1.5,
            (15, 54)
        ));
    }

    #[test]
    fn inside_on_monitor_left_of_primary() {
        assert!(pointer_inside(
            (-1920, 8),
            collapsed(0.0, 0.0, 146.0, 36.0),
            1.0,
            (-1920, 8)
        ));
    }

    #[test]
    fn outside_left_of_monitor_on_secondary_monitor() {
        assert!(!pointer_inside(
            (-1920, 8),
            collapsed(0.0, 0.0, 146.0, 36.0),
            1.0,
            (-1921, 8)
        ));
    }

    #[test]
    fn zero_width_collapsed_rect_contains_nothing() {
        assert!(!pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 0.0, 36.0),
            1.0,
            (10, 0)
        ));
    }

    #[test]
    fn zero_height_collapsed_rect_contains_nothing() {
        assert!(!pointer_inside(
            (0, 0),
            collapsed(10.0, 0.0, 100.0, 0.0),
            1.0,
            (10, 0)
        ));
    }
}
