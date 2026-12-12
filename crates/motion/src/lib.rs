use std::time::Duration;

pub mod hover;
pub mod notice;
pub mod spring;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Collapsed,
    Expanded,
}

pub const SETTLE: Duration = Duration::from_millis(600);
pub const HEADROOM: f32 = 1.12;

const OMEGA: f32 = 19.6;
const ZETA_EXPAND: f32 = 0.6;
const ZETA_COLLAPSE: f32 = 0.75;

// Step response of an underdamped spring: 1 − e^(−ζωt) · (cos(ωd·t) + (ζω/ωd) · sin(ωd·t)).
pub fn spring_progress(elapsed: Duration, toward: Side) -> f32 {
    if elapsed >= SETTLE {
        return 1.0;
    }
    let zeta = match toward {
        Side::Expanded => ZETA_EXPAND,
        Side::Collapsed => ZETA_COLLAPSE,
    };
    let omega_d = OMEGA * (1.0 - zeta * zeta).sqrt();
    let t = elapsed.as_secs_f32();
    let decay = (-zeta * OMEGA * t).exp();
    let phase = omega_d * t;
    1.0 - decay * (phase.cos() + (zeta * OMEGA / omega_d) * phase.sin())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogicalSize {
    pub width: f32,
    pub height: f32,
}

pub fn frame_size(
    collapsed_height: f32,
    expanded: LogicalSize,
    previous: Option<LogicalSize>,
) -> LogicalSize {
    let grown = LogicalSize {
        width: (expanded.width * HEADROOM).ceil(),
        height: (collapsed_height + (expanded.height - collapsed_height) * HEADROOM)
            .ceil()
            .max(collapsed_height),
    };
    match previous {
        Some(earlier) => LogicalSize {
            width: grown.width.max(earlier.width),
            height: grown.height.max(earlier.height),
        },
        None => grown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(elapsed: u64) -> Duration {
        Duration::from_millis(elapsed)
    }

    fn size(width: f32, height: f32) -> LogicalSize {
        LogicalSize { width, height }
    }

    fn approx(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 0.001, "{actual} vs {expected}");
    }

    #[test]
    fn expand_at_zero_ms_is_zero() {
        approx(spring_progress(ms(0), Side::Expanded), 0.0);
    }

    #[test]
    fn expand_at_100_ms() {
        approx(spring_progress(ms(100), Side::Expanded), 0.76776);
    }

    #[test]
    fn expand_at_200_ms_peaks() {
        approx(spring_progress(ms(200), Side::Expanded), 1.09478);
    }

    #[test]
    fn expand_at_400_ms_dips_below_one() {
        approx(spring_progress(ms(400), Side::Expanded), 0.99102);
    }

    #[test]
    fn expand_at_599_ms() {
        approx(spring_progress(ms(599), Side::Expanded), 1.00085);
    }

    #[test]
    fn expand_at_599_ms_is_not_exactly_one() {
        assert_ne!(spring_progress(ms(599), Side::Expanded), 1.0);
    }

    #[test]
    fn settle_is_six_hundred_milliseconds() {
        assert_eq!(SETTLE, Duration::from_millis(600));
    }

    #[test]
    fn expand_at_600_ms_is_exactly_one() {
        assert_eq!(spring_progress(ms(600), Side::Expanded), 1.0);
    }

    #[test]
    fn expand_at_five_seconds_is_exactly_one() {
        assert_eq!(spring_progress(ms(5000), Side::Expanded), 1.0);
    }

    #[test]
    fn collapse_at_zero_ms_is_zero() {
        approx(spring_progress(ms(0), Side::Collapsed), 0.0);
    }

    #[test]
    fn collapse_at_100_ms() {
        approx(spring_progress(ms(100), Side::Collapsed), 0.68674);
    }

    #[test]
    fn collapse_at_242_ms_peaks() {
        approx(spring_progress(ms(242), Side::Collapsed), 1.02838);
    }

    #[test]
    fn collapse_at_400_ms() {
        approx(spring_progress(ms(400), Side::Collapsed), 1.00155);
    }

    #[test]
    fn collapse_at_600_ms_is_exactly_one() {
        assert_eq!(spring_progress(ms(600), Side::Collapsed), 1.0);
    }

    #[test]
    fn progress_stays_between_zero_and_headroom_every_millisecond() {
        for toward in [Side::Expanded, Side::Collapsed] {
            for elapsed in 0..=600 {
                let progress = spring_progress(ms(elapsed), toward);
                assert!(
                    (0.0..HEADROOM).contains(&progress),
                    "{toward:?} at {elapsed} ms: {progress}"
                );
            }
        }
    }

    #[test]
    fn frame_fits_the_spring_overshoot() {
        assert_eq!(
            frame_size(36.0, size(380.0, 188.0), None),
            size(426.0, 207.0)
        );
    }

    #[test]
    fn frame_width_rounds_up_even_below_half() {
        assert_eq!(frame_size(36.0, size(301.0, 36.0), None), size(338.0, 36.0));
    }

    #[test]
    fn frame_never_shrinks() {
        assert_eq!(
            frame_size(36.0, size(380.0, 188.0), Some(size(430.0, 250.0))),
            size(430.0, 250.0)
        );
    }

    #[test]
    fn frame_grows_from_smaller_previous() {
        assert_eq!(
            frame_size(36.0, size(380.0, 188.0), Some(size(400.0, 100.0))),
            size(426.0, 207.0)
        );
    }

    #[test]
    fn frame_axes_grow_independently() {
        assert_eq!(
            frame_size(36.0, size(380.0, 188.0), Some(size(400.0, 300.0))),
            size(426.0, 300.0)
        );
    }

    #[test]
    fn frame_never_below_collapsed_height() {
        assert_eq!(frame_size(36.0, size(380.0, 0.0), None), size(426.0, 36.0));
    }

    #[test]
    fn frame_at_collapsed_height_stays_there() {
        assert_eq!(frame_size(36.0, size(380.0, 36.0), None), size(426.0, 36.0));
    }
}
