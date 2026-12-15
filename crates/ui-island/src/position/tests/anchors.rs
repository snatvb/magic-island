use super::*;

#[test]
fn anchor_alignment_maps_top_left() {
    assert_eq!(
        anchor_alignment(Anchor::TopLeft),
        (HorizontalAnchor::Left, VerticalAnchor::Top)
    );
}

#[test]
fn anchor_alignment_maps_top_center() {
    assert_eq!(
        anchor_alignment(Anchor::TopCenter),
        (HorizontalAnchor::Center, VerticalAnchor::Top)
    );
}

#[test]
fn anchor_alignment_maps_top_right() {
    assert_eq!(
        anchor_alignment(Anchor::TopRight),
        (HorizontalAnchor::Right, VerticalAnchor::Top)
    );
}

#[test]
fn anchor_alignment_maps_bottom_left() {
    assert_eq!(
        anchor_alignment(Anchor::BottomLeft),
        (HorizontalAnchor::Left, VerticalAnchor::Bottom)
    );
}

#[test]
fn anchor_alignment_maps_bottom_center() {
    assert_eq!(
        anchor_alignment(Anchor::BottomCenter),
        (HorizontalAnchor::Center, VerticalAnchor::Bottom)
    );
}

#[test]
fn anchor_alignment_maps_bottom_right() {
    assert_eq!(
        anchor_alignment(Anchor::BottomRight),
        (HorizontalAnchor::Right, VerticalAnchor::Bottom)
    );
}

#[test]
fn horizontal_align_left_is_zero() {
    assert_eq!(horizontal_align(HorizontalAnchor::Left), 0.0);
}

#[test]
fn horizontal_align_center_is_one_half() {
    assert_eq!(horizontal_align(HorizontalAnchor::Center), 0.5);
}

#[test]
fn horizontal_align_right_is_one() {
    assert_eq!(horizontal_align(HorizontalAnchor::Right), 1.0);
}

#[test]
fn vertical_align_top_is_zero() {
    assert_eq!(vertical_align(VerticalAnchor::Top), 0.0);
}

#[test]
fn vertical_align_bottom_is_one() {
    assert_eq!(vertical_align(VerticalAnchor::Bottom), 1.0);
}

#[test]
fn anchor_for_maps_left_top() {
    assert_eq!(
        anchor_for(HorizontalAnchor::Left, VerticalAnchor::Top),
        Anchor::TopLeft
    );
}

#[test]
fn anchor_for_maps_center_top() {
    assert_eq!(
        anchor_for(HorizontalAnchor::Center, VerticalAnchor::Top),
        Anchor::TopCenter
    );
}

#[test]
fn anchor_for_maps_right_top() {
    assert_eq!(
        anchor_for(HorizontalAnchor::Right, VerticalAnchor::Top),
        Anchor::TopRight
    );
}

#[test]
fn anchor_for_maps_left_bottom() {
    assert_eq!(
        anchor_for(HorizontalAnchor::Left, VerticalAnchor::Bottom),
        Anchor::BottomLeft
    );
}

#[test]
fn anchor_for_maps_center_bottom() {
    assert_eq!(
        anchor_for(HorizontalAnchor::Center, VerticalAnchor::Bottom),
        Anchor::BottomCenter
    );
}

#[test]
fn anchor_for_maps_right_bottom() {
    assert_eq!(
        anchor_for(HorizontalAnchor::Right, VerticalAnchor::Bottom),
        Anchor::BottomRight
    );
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
