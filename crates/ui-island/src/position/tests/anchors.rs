use super::*;

#[test]
fn anchors_map_to_alignments_both_ways() {
    let rows = [
        (
            Anchor::TopLeft,
            HorizontalAnchor::Left,
            VerticalAnchor::Top,
            0.0,
            0.0,
        ),
        (
            Anchor::TopCenter,
            HorizontalAnchor::Center,
            VerticalAnchor::Top,
            0.5,
            0.0,
        ),
        (
            Anchor::TopRight,
            HorizontalAnchor::Right,
            VerticalAnchor::Top,
            1.0,
            0.0,
        ),
        (
            Anchor::BottomLeft,
            HorizontalAnchor::Left,
            VerticalAnchor::Bottom,
            0.0,
            1.0,
        ),
        (
            Anchor::BottomCenter,
            HorizontalAnchor::Center,
            VerticalAnchor::Bottom,
            0.5,
            1.0,
        ),
        (
            Anchor::BottomRight,
            HorizontalAnchor::Right,
            VerticalAnchor::Bottom,
            1.0,
            1.0,
        ),
    ];
    for (anchor, horizontal, vertical, h_align, v_align) in rows {
        assert_eq!(
            anchor_alignment(anchor),
            (horizontal, vertical),
            "{anchor:?}"
        );
        assert_eq!(anchor_for(horizontal, vertical), anchor, "{anchor:?}");
        assert_eq!(horizontal_align(horizontal), h_align, "{anchor:?}");
        assert_eq!(vertical_align(vertical), v_align, "{anchor:?}");
    }
}

#[test]
fn anchor_for_inverts_anchor_alignment() {
    let anchors = [
        Anchor::TopLeft,
        Anchor::TopCenter,
        Anchor::TopRight,
        Anchor::BottomLeft,
        Anchor::BottomCenter,
        Anchor::BottomRight,
    ];
    for anchor in anchors {
        let (horizontal, vertical) = anchor_alignment(anchor);
        assert_eq!(anchor_for(horizontal, vertical), anchor);
    }
}
