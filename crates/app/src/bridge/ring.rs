use magic_island_core::island::LimitRing;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RingTone {
    Calm,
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
    RingView {
        mark_percent: shown_mark(ring.time_left_percent),
        ..ring_view(ring.used_percent)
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
    }
}
