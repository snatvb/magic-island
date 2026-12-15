use super::*;

#[test]
fn island_screen_rect_follows_the_window_origin() {
    assert_eq!(
        island_screen_rect((1707, 8), collapsed(140.0, 0.0, 146.0, 36.0), 1.0),
        rect(1847, 8, 1993, 44)
    );
}

#[test]
fn island_screen_rect_scales_and_rounds_half_away_from_zero() {
    assert_eq!(
        island_screen_rect((0, 0), collapsed(10.4, 0.0, 100.0, 36.0), 1.5),
        rect(16, 0, 166, 54)
    );
}

#[test]
fn island_screen_rect_rounds_on_a_negative_side_monitor() {
    assert_eq!(
        island_screen_rect((-1920, 100), collapsed(0.0, 0.0, 146.0, 36.0), 1.25),
        rect(-1920, 100, -1737, 145)
    );
}
