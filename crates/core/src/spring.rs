use std::time::Instant;

use crate::motion::{SETTLE, Side, spring_progress};

pub struct SpringValue {
    value: f32,
    target: f32,
    animation: Option<Animation>,
}

#[derive(Clone, Copy)]
struct Animation {
    from: f32,
    start: Instant,
    toward: Side,
}

impl SpringValue {
    pub fn new(value: f32) -> Self {
        SpringValue {
            value,
            target: value,
            animation: None,
        }
    }

    pub fn retarget(&mut self, target: f32, now: Instant) {
        if target == self.target {
            return;
        }
        let from = self.advance(now);
        self.target = target;
        if target == from {
            self.animation = None;
            return;
        }
        let toward = if target > from {
            Side::Expanded
        } else {
            Side::Collapsed
        };
        self.animation = Some(Animation {
            from,
            start: now,
            toward,
        });
    }

    pub fn advance(&mut self, now: Instant) -> f32 {
        if let Some(animation) = self.animation {
            let elapsed = now.saturating_duration_since(animation.start);
            let progress = spring_progress(elapsed, animation.toward);
            self.value = animation.from + (self.target - animation.from) * progress;
            if elapsed >= SETTLE {
                self.value = self.target;
                self.animation = None;
            }
        }
        self.value
    }

    pub fn is_settled(&self) -> bool {
        self.animation.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn approx(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.01, "{actual} vs {expected}");
    }

    fn after(start: Instant, millis: u64) -> Instant {
        start + Duration::from_millis(millis)
    }

    #[test]
    fn a_new_value_rests_where_it_starts() {
        let mut motion = SpringValue::new(120.0);
        assert!(motion.is_settled());
        assert_eq!(motion.advance(Instant::now()), 120.0);
    }

    #[test]
    fn rising_starts_from_the_old_value() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        assert!(!motion.is_settled());
        assert_eq!(motion.advance(start), 100.0);
    }

    #[test]
    fn rising_follows_the_expand_spring() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        approx(
            motion.advance(after(start, 100)),
            100.0 + 100.0 * spring_progress(Duration::from_millis(100), Side::Expanded),
        );
        approx(motion.advance(after(start, 200)), 209.478);
    }

    #[test]
    fn falling_follows_the_collapse_spring() {
        let start = Instant::now();
        let mut motion = SpringValue::new(200.0);
        motion.retarget(100.0, start);
        approx(motion.advance(after(start, 100)), 200.0 - 100.0 * 0.68674);
    }

    #[test]
    fn the_value_lands_exactly_on_the_target_and_settles() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        motion.advance(after(start, 599));
        assert!(!motion.is_settled());
        assert_eq!(motion.advance(after(start, 600)), 200.0);
        assert!(motion.is_settled());
    }

    #[test]
    fn a_new_target_mid_flight_continues_from_the_current_value() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        let midway = motion.advance(after(start, 100));
        motion.retarget(150.0, after(start, 100));
        assert_eq!(motion.advance(after(start, 100)), midway);
        approx(motion.advance(after(start, 700)), 150.0);
    }

    #[test]
    fn a_reversal_mid_flight_falls_with_the_collapse_spring() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        let midway = motion.advance(after(start, 100));
        motion.retarget(100.0, after(start, 100));
        approx(
            motion.advance(after(start, 200)),
            midway + (100.0 - midway) * 0.68674,
        );
    }

    #[test]
    fn the_same_target_again_does_not_restart_the_spring() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        motion.retarget(200.0, after(start, 300));
        assert_eq!(motion.advance(after(start, 600)), 200.0);
        assert!(motion.is_settled());
    }

    #[test]
    fn retargeting_to_the_resting_value_stays_settled() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(100.0, start);
        assert!(motion.is_settled());
    }

    #[test]
    fn returning_to_the_current_value_mid_flight_stops_there() {
        let start = Instant::now();
        let mut motion = SpringValue::new(100.0);
        motion.retarget(200.0, start);
        motion.advance(after(start, 600));
        motion.retarget(100.0, after(start, 700));
        motion.retarget(200.0, after(start, 700));
        assert!(motion.is_settled());
        assert_eq!(motion.advance(after(start, 800)), 200.0);
    }
}
