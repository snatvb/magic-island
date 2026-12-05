use magic_island_core::island::LimitRing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingTone {
    Calm,
    OnPace,
    OverPace,
    Warning,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingView {
    pub left_percent: f64,
    pub tone: RingTone,
    pub mark_percent: Option<f64>,
}

pub(crate) const LOW_LEFT: f64 = 10.0;
const WARNING_LEFT: f64 = 30.0;

pub fn shown_left(used_percent: f64) -> f64 {
    (100.0 - used_percent).clamp(0.0, 100.0).round() + 0.0
}

pub fn ring_view(used_percent: f64) -> RingView {
    let left = shown_left(used_percent);
    let tone = if left <= LOW_LEFT {
        RingTone::Danger
    } else if left <= WARNING_LEFT {
        RingTone::Warning
    } else {
        RingTone::Calm
    };
    RingView {
        left_percent: (100.0 - used_percent).clamp(0.0, 100.0),
        tone,
        mark_percent: None,
    }
}

pub fn ring_marked(ring: &LimitRing) -> RingView {
    let base = ring_view(ring.used_percent);
    let mark_percent = shown_mark(ring.time_left_percent);
    RingView {
        tone: match base.tone {
            RingTone::Calm => pace_tone(base.left_percent, mark_percent),
            low_limit => low_limit,
        },
        mark_percent,
        ..base
    }
}

fn pace_tone(left: f64, mark_percent: Option<f64>) -> RingTone {
    match mark_percent {
        Some(mark) if left >= mark => RingTone::OnPace,
        Some(_) => RingTone::OverPace,
        None => RingTone::Calm,
    }
}

fn shown_mark(time_left_percent: f64) -> Option<f64> {
    (0.0..100.0)
        .contains(&time_left_percent)
        .then_some(time_left_percent)
}

pub(super) fn tone_index(tone: RingTone) -> i32 {
    match tone {
        RingTone::Calm => 0,
        RingTone::Warning => 1,
        RingTone::Danger => 2,
        RingTone::OnPace => 3,
        RingTone::OverPace => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_core::limits::LimitKind;

    fn limit_ring(used_percent: f64, time_left_percent: f64) -> LimitRing {
        LimitRing {
            kind: LimitKind::FiveHour,
            used_percent,
            time_left_percent,
        }
    }

    #[test]
    fn ring_marked_picks_the_tone_from_the_limit_then_the_pace() {
        let cases = [
            (91.0, 50.0, RingTone::Danger),
            (90.0, 5.0, RingTone::Danger),
            (89.0, 50.0, RingTone::Warning),
            (70.0, 50.0, RingTone::Warning),
            (69.0, 31.0, RingTone::OnPace),
            (69.0, 32.0, RingTone::OverPace),
            (40.0, 50.0, RingTone::OnPace),
            (40.0, 100.0, RingTone::Calm),
            (40.0, 0.0, RingTone::OnPace),
            (40.0, -1.0, RingTone::Calm),
        ];
        for (used_percent, time_left_percent, tone) in cases {
            assert_eq!(
                ring_marked(&limit_ring(used_percent, time_left_percent)).tone,
                tone,
                "used {used_percent}%, time left {time_left_percent}%",
            );
        }
    }

    #[test]
    fn the_pace_tone_agrees_with_the_drawn_arc_and_mark() {
        let cases = [
            (69.4, 30.9),
            (39.4, 60.9),
            (39.6, 60.5),
            (50.0, 50.0),
            (0.0, 99.9),
            (100.0, 0.0),
        ];
        let mut disagreements = Vec::new();
        for (used_percent, time_left_percent) in cases {
            let view = ring_marked(&limit_ring(used_percent, time_left_percent));
            let Some(mark) = view.mark_percent else {
                continue;
            };
            let pace_tone = matches!(view.tone, RingTone::OnPace | RingTone::OverPace);
            if !pace_tone {
                continue;
            }
            let arc_reaches_mark = view.left_percent >= mark;
            if arc_reaches_mark != (view.tone == RingTone::OnPace) {
                disagreements.push((
                    used_percent,
                    time_left_percent,
                    view.left_percent,
                    mark,
                    view.tone,
                ));
            }
        }
        assert!(disagreements.is_empty(), "{disagreements:?}");
    }

    #[test]
    fn tone_index_numbers_the_five_tones_for_the_slint_ring() {
        let cases = [
            (RingTone::Calm, 0),
            (RingTone::Warning, 1),
            (RingTone::Danger, 2),
            (RingTone::OnPace, 3),
            (RingTone::OverPace, 4),
        ];
        for (tone, index) in cases {
            assert_eq!(tone_index(tone), index, "{tone:?}");
        }
    }
}
