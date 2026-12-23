use super::*;

const UNNAMED: &str = "[sync]\nport = 5000\nconnect = [\"mac\", \"nas\"]\n";
const NAME_Y: f32 = 218.0;
const FIRST_SEGMENT_X: f32 = 470.0;
const EMPTY_PLACES: [(f32, f32); 3] = [(300.0, 60.0), (200.0, 98.0), (172.0, 860.0)];
const WHOLE_PAGE_PX: u32 = 1_460;
const CONTROLS: [(f32, f32, &str); 14] = [
    (SWITCH_X, 142.0, "enabled = false"),
    (FIRST_SEGMENT_X, 292.0, "icon = "),
    (LINK_X, 345.0, "connect = [\"nas\"]"),
    (LINK_X, 443.0, "connect = [\"mac\", \"nas\"]"),
    (SWITCH_X, 502.0, "accept = [\"mac\", \"nas\"]"),
    (SWITCH_X, 580.0, "share_settings = true"),
    (SWITCH_X, 658.0, "share_prices = true"),
    (
        FIRST_SEGMENT_X,
        778.0,
        "machines_in_island = \"this_machine\"",
    ),
    (
        FIRST_SEGMENT_X,
        838.0,
        "machines_in_rows = \"this_machine\"",
    ),
    (SWITCH_X, 883.0, "machines_look = \"icons\""),
    (
        FIRST_SEGMENT_X,
        943.0,
        "machines_in_totals = \"this_machine\"",
    ),
    (
        FIRST_SEGMENT_X,
        1003.0,
        "machines_in_limits = \"this_machine\"",
    ),
    (FIRST_SEGMENT_X, 1100.0, "share_window = \"five_hour\""),
    (FIRST_SEGMENT_X, 1_225.0, "update_channel = \"stable\""),
];

fn typing_a_name(name: &str) -> Rig {
    let rig = Rig::new(name, UNNAMED);
    rig.click(FIELD_X, NAME_Y);
    rig.type_text("pc");
    assert_eq!(rig.stored().name, None);
    rig
}

#[test]
fn a_click_on_an_empty_place_takes_the_typed_name() {
    for (index, (x, y)) in EMPTY_PLACES.into_iter().enumerate() {
        let rig = typing_a_name(&format!("focus-empty-{index}"));
        rig.click(x, y);
        assert_eq!(rig.stored().name.as_deref(), Some("pc"), "{x} {y}");
        assert_eq!(rig.sync.applied.borrow().len(), 1, "{x} {y}");
    }
}

#[test]
fn a_click_on_a_control_does_its_work_and_takes_the_typed_name() {
    let mut keep_the_focus = Vec::new();
    for (index, (x, y, work)) in CONTROLS.into_iter().enumerate() {
        let rig = typing_a_name(&format!("focus-control-{index}"));
        render_last_window(SIZE.0, WHOLE_PAGE_PX);
        rig.click(x, y);
        let stored = std::fs::read_to_string(&rig.path).unwrap();
        assert!(stored.contains(work), "{work}: {stored}");
        if !stored.contains("name = \"pc\"") {
            keep_the_focus.push(work);
        }
    }
    assert!(keep_the_focus.is_empty(), "{keep_the_focus:?}");
}

#[test]
fn a_refused_name_gives_way_to_the_old_one_after_a_click_beside() {
    let rig = Rig::new(
        "focus-refused",
        "[sync]\nname = \"pc\"\nconnect = [\"mac\"]\n",
    );
    let before = render_last_window_to_buffer(SIZE.0, SIZE.1);
    rig.click(FIELD_X, NAME_Y);
    rig.press('/'.into());
    rig.click(EMPTY_PLACES[0].0, EMPTY_PLACES[0].1);
    assert_eq!(rig.status_line(), refused("This name cannot be used"));
    rig.state().set_status("".into());
    advance_time(SECOND);
    assert!(before == render_last_window_to_buffer(SIZE.0, SIZE.1));
}
