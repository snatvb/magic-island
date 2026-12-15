use super::*;

#[test]
fn dragged_origin_follows_the_cursor_offset() {
    assert_eq!(dragged_origin((500, 20), (100, 8), (530, 10)), (130, -2));
}

#[test]
fn dragged_origin_stays_when_the_cursor_does_not_move() {
    assert_eq!(dragged_origin((500, 20), (100, 8), (500, 20)), (100, 8));
}

#[test]
fn dragged_origin_handles_negative_coordinates() {
    assert_eq!(
        dragged_origin((-10, 5), (-400, 0), (-900, 300)),
        (-1290, 295)
    );
}
