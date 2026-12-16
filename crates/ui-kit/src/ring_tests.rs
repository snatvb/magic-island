use crate::ring::{RingTone, ring_view, shown_left};

#[test]
fn ring_view_and_shown_left_follow_the_used_percent() {
    let cases = [
        (-5.0, 100.0, RingTone::Calm, 100.0),
        (0.0, 100.0, RingTone::Calm, 100.0),
        (25.0, 75.0, RingTone::Calm, 75.0),
        (69.4, 100.0 - 69.4, RingTone::Calm, 31.0),
        (69.6, 100.0 - 69.6, RingTone::Warning, 30.0),
        (70.0, 30.0, RingTone::Warning, 30.0),
        (89.4, 100.0 - 89.4, RingTone::Warning, 11.0),
        (89.6, 100.0 - 89.6, RingTone::Danger, 10.0),
        (90.0, 10.0, RingTone::Danger, 10.0),
        (100.0, 0.0, RingTone::Danger, 0.0),
        (100.4, 0.0, RingTone::Danger, 0.0),
        (130.0, 0.0, RingTone::Danger, 0.0),
    ];
    for (used_percent, left_percent, tone, shown) in cases {
        let view = ring_view(used_percent);
        assert_eq!(
            (view.left_percent, view.tone),
            (left_percent, tone),
            "used {used_percent}%",
        );
        let shown_value = shown_left(used_percent);
        assert_eq!(shown_value, shown, "shown left, used {used_percent}%");
        assert!(
            shown_value.is_sign_positive(),
            "minus zero, used {used_percent}%",
        );
    }
}
