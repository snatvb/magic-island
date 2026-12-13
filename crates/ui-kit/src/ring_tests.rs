use crate::ring::{RingTone, ring_view, shown_left};

fn ring_at(used_percent: f64) -> (f64, RingTone) {
    let view = ring_view(used_percent);
    (view.left_percent, view.tone)
}

#[test]
fn the_ring_shrinks_as_the_limit_is_used() {
    assert_eq!(ring_at(25.0), (75.0, RingTone::Calm));
    assert_eq!(ring_at(69.4), (100.0 - 69.4, RingTone::Calm));
}

#[test]
fn the_ring_warns_from_seventy_percent_used() {
    assert_eq!(ring_at(70.0), (30.0, RingTone::Warning));
    assert_eq!(ring_at(89.4), (100.0 - 89.4, RingTone::Warning));
}

#[test]
fn the_ring_turns_red_from_ninety_percent_used() {
    assert_eq!(ring_at(90.0), (10.0, RingTone::Danger));
    assert_eq!(ring_at(100.0), (0.0, RingTone::Danger));
}

#[test]
fn an_overrun_limit_leaves_an_empty_ring() {
    assert_eq!(ring_at(130.0), (0.0, RingTone::Danger));
}

#[test]
fn a_negative_reading_still_fills_the_ring_at_most_once() {
    assert_eq!(ring_at(-5.0), (100.0, RingTone::Calm));
}

#[test]
fn shown_left_never_shows_a_negative_or_minus_zero() {
    assert_eq!(shown_left(100.4), 0.0);
    assert!(shown_left(100.4).is_sign_positive());
    assert_eq!(shown_left(130.0), 0.0);
    assert!(shown_left(130.0).is_sign_positive());
}

#[test]
fn shown_left_shows_the_whole_percent_the_ring_is_drawn_at() {
    assert_eq!(shown_left(89.6), 10.0);
    assert_eq!(shown_left(89.4), 11.0);
    assert_eq!(shown_left(0.0), 100.0);
}

#[test]
fn the_ring_turns_red_where_the_bar_says_ten_percent_left() {
    assert_eq!(ring_view(89.6).tone, RingTone::Danger);
    assert_eq!(ring_view(89.4).tone, RingTone::Warning);
}

#[test]
fn the_ring_turns_amber_where_the_bar_says_thirty_percent_left() {
    assert_eq!(ring_view(69.6).tone, RingTone::Warning);
    assert_eq!(ring_view(69.4).tone, RingTone::Calm);
}
