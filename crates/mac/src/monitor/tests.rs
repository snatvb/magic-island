use super::nearest::nearest_index;
use crate::coords::tests::MIXED_SCALE_LAYOUTS;

#[test]
fn the_cursor_on_a_mixed_scale_secondary_picks_the_secondary() {
    for layout in MIXED_SCALE_LAYOUTS {
        let desktop = layout.desktop();
        let frames = [
            desktop.screen_rect(layout.primary.frame),
            desktop.screen_rect(layout.secondary.frame),
        ];
        let cursor = desktop.screen_point(layout.cursor_on_secondary);
        assert_eq!(
            nearest_index(&frames, cursor.0, cursor.1),
            Some(1),
            "{}: cursor {cursor:?} frames {frames:?}",
            layout.name
        );
    }
}
