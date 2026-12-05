use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_core::motion::{Side, spring_progress};

use super::invented::at;

pub const FRAMES_PER_SECOND: u32 = 60;
pub const LENGTH: Duration = Duration::from_secs(14);
pub const EXPAND_AT: Duration = Duration::from_millis(9_500);
pub const COLLAPSE_AT: Duration = Duration::from_secs(12);

pub struct Moment {
    pub wall: DateTime<Utc>,
    pub expansion: f32,
}

pub fn frame_count() -> u32 {
    LENGTH.as_secs() as u32 * FRAMES_PER_SECOND
}

pub fn frame_time(index: u32) -> Duration {
    Duration::from_secs_f64(f64::from(index) / f64::from(FRAMES_PER_SECOND))
}

pub fn moment_at(elapsed: Duration) -> Moment {
    Moment {
        wall: at(super::invented::VIDEO_START) + TimeDelta::seconds(elapsed.as_secs() as i64),
        expansion: expansion_at(elapsed),
    }
}

pub fn expansion_at(elapsed: Duration) -> f32 {
    if elapsed < EXPAND_AT {
        return 0.0;
    }
    if elapsed < COLLAPSE_AT {
        return spring_progress(elapsed - EXPAND_AT, Side::Expanded);
    }
    1.0 - spring_progress(elapsed - COLLAPSE_AT, Side::Collapsed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marketing::invented::{VIDEO_AGENTS, prices, snapshot};
    use magic_island_core::island::Collapsed;

    fn running_count(elapsed: Duration) -> usize {
        let moment = moment_at(elapsed);
        match snapshot(moment.wall, &VIDEO_AGENTS, &prices()).collapsed {
            Collapsed::Running { count, .. } => count,
            Collapsed::Idle { .. } => 0,
        }
    }

    #[test]
    fn agents_join_on_the_scripted_seconds() {
        let cases = [(0.0, 0), (3.0, 1), (7.0, 2)];
        for (seconds, expected) in cases {
            let elapsed = Duration::from_secs_f64(seconds);
            assert_eq!(running_count(elapsed), expected, "at {seconds} s");
        }
    }

    #[test]
    fn panel_is_part_way_open_at_ten_seconds() {
        let expansion = moment_at(Duration::from_secs(10)).expansion;
        assert!(0.0 < expansion && expansion < 1.0, "{expansion}");
    }

    #[test]
    fn panel_is_closed_before_it_opens() {
        assert_eq!(expansion_at(Duration::from_secs(9)), 0.0);
    }

    #[test]
    fn panel_closes_after_twelve_seconds() {
        assert_eq!(expansion_at(LENGTH), 0.0);
    }

    #[test]
    fn video_has_one_frame_per_sixtieth_second() {
        assert_eq!(frame_count(), 840);
        assert_eq!(frame_time(60), Duration::from_secs(1));
    }

    #[test]
    fn running_amount_ticks_up_during_the_clip() {
        let running_total = |seconds: f64| match snapshot(
            moment_at(Duration::from_secs_f64(seconds)).wall,
            &VIDEO_AGENTS,
            &prices(),
        )
        .collapsed
        {
            Collapsed::Running { total_usd, .. } => total_usd,
            Collapsed::Idle { .. } => 0.0,
        };
        assert!(running_total(4.0) < running_total(10.0));
    }

    fn running_speed(seconds: f64) -> Option<f64> {
        snapshot(
            moment_at(Duration::from_secs_f64(seconds)).wall,
            &VIDEO_AGENTS,
            &prices(),
        )
        .live_tokens_per_second
    }

    #[test]
    fn running_speed_holds_within_a_second() {
        assert_eq!(running_speed(7.2), running_speed(7.7));
        assert_ne!(running_speed(7.7), running_speed(8.2));
    }
}
