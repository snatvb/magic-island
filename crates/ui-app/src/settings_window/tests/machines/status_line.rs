use super::*;

const LINES: std::ops::Range<usize> = SIZE.1 as usize - 28..SIZE.1 as usize;
const RIGHT_PADDING: std::ops::Range<usize> = 698..720;

#[test]
fn a_long_status_ends_inside_the_window() {
    let rig = Rig::new("status-long", TWO_MACHINES);
    let pasted = "a sentence pasted by mistake ".repeat(8);
    let drawn = |status: &str| {
        rig.state().set_status(status.into());
        advance_time(SECOND);
        render_last_window_to_buffer(SIZE.0, SIZE.1)
    };
    let empty = drawn("");
    let filled = drawn(&pasted);
    assert!(empty != filled);
    let width = SIZE.0 as usize;
    for y in LINES {
        let right = y * width + RIGHT_PADDING.start..y * width + RIGHT_PADDING.end;
        assert!(empty[right.clone()] == filled[right], "{y}");
    }
}
