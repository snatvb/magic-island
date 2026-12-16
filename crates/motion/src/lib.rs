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

    const SAMPLE_TOLERANCE: f32 = 0.001;
    const EXACT: f32 = 0.0;

    fn ms(elapsed: u64) -> Duration {
        Duration::from_millis(elapsed)
    }

    fn size(width: f32, height: f32) -> LogicalSize {
        LogicalSize { width, height }
    }

    #[test]
    fn expand_at_599_ms_is_not_exactly_one() {
        assert_ne!(spring_progress(ms(599), Side::Expanded), 1.0);
    }

    #[test]
    fn spring_progress_matches_its_samples() {
        let samples: [(Side, u64, f32, f32); 12] = [
            (Side::Expanded, 0, 0.0, SAMPLE_TOLERANCE),
            (Side::Expanded, 100, 0.76776, SAMPLE_TOLERANCE),
            (Side::Expanded, 200, 1.09478, SAMPLE_TOLERANCE),
            (Side::Expanded, 400, 0.99102, SAMPLE_TOLERANCE),
            (Side::Expanded, 599, 1.00085, SAMPLE_TOLERANCE),
            (Side::Expanded, 600, 1.0, EXACT),
            (Side::Expanded, 5000, 1.0, EXACT),
            (Side::Collapsed, 0, 0.0, SAMPLE_TOLERANCE),
            (Side::Collapsed, 100, 0.68674, SAMPLE_TOLERANCE),
            (Side::Collapsed, 242, 1.02838, SAMPLE_TOLERANCE),
            (Side::Collapsed, 400, 1.00155, SAMPLE_TOLERANCE),
            (Side::Collapsed, 600, 1.0, EXACT),
        ];
        for (toward, elapsed, expected, tolerance) in samples {
            let actual = spring_progress(ms(elapsed), toward);
            assert!(
                (actual - expected).abs() <= tolerance,
                "{toward:?} at {elapsed} ms: {actual} vs {expected}"
            );
        }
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
    fn frame_size_matches_its_cases() {
        let cases = [
            (
                "fits the spring overshoot",
                36.0,
                size(380.0, 188.0),
                None,
                size(426.0, 207.0),
            ),
            (
                "width rounds up even below half",
                36.0,
                size(301.0, 36.0),
                None,
                size(338.0, 36.0),
            ),
            (
                "never shrinks",
                36.0,
                size(380.0, 188.0),
                Some(size(430.0, 250.0)),
                size(430.0, 250.0),
            ),
            (
                "grows from smaller previous",
                36.0,
                size(380.0, 188.0),
                Some(size(400.0, 100.0)),
                size(426.0, 207.0),
            ),
            (
                "axes grow independently",
                36.0,
                size(380.0, 188.0),
                Some(size(400.0, 300.0)),
                size(426.0, 300.0),
            ),
            (
                "never below collapsed height",
                36.0,
                size(380.0, 0.0),
                None,
                size(426.0, 36.0),
            ),
            (
                "at collapsed height stays there",
                36.0,
                size(380.0, 36.0),
                None,
                size(426.0, 36.0),
            ),
        ];
        for (name, collapsed_height, expanded, previous, expected) in cases {
            assert_eq!(
                frame_size(collapsed_height, expanded, previous),
                expected,
                "{name}"
            );
        }
    }
}
