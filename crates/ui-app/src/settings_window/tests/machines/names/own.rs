use super::*;

const FIELD_LINES: Range<usize> = 202..234;
const FIELD_COLUMNS: Range<usize> = 434..672;
const OWN_Y: f32 = 218.0;

fn name_from_outside(rig: &Rig, name: &str) {
    *rig.sync.wishes.borrow_mut() = Wishes {
        icon: None,
        name: Some(name.to_string()),
        update: None,
    };
    rig.panel.keep_shared();
    advance_time(Duration::ZERO);
}

fn field() -> Vec<u8> {
    advance_time(SECOND);
    part_of(&page(), FIELD_LINES, FIELD_COLUMNS)
}

fn assert_field_shows(name: &str) {
    let shown = field();
    let text = format!("[sync]\nname = \"{name}\"\nconnect = [\"mac\", \"nas\"]\n");
    let _rig = Rig::new("names-own-expected", &text);
    assert!(shown == field(), "the field does not show {name}");
}

fn leave_the_field(rig: &Rig) {
    rig.click(EMPTY_PLACE.0, EMPTY_PLACE.1);
}

#[test]
fn a_name_from_another_machine_is_shown_at_once_also_after_an_edit() {
    let rig = Rig::new("names-own-shown", TWO_MACHINES);
    name_from_outside(&rig, "office");
    rig.click(FIELD_X, OWN_Y);
    rig.press(Key::End.into());
    type_and_enter(&rig, "2");
    leave_the_field(&rig);
    assert_eq!(rig.stored().name.as_deref(), Some("office2"));
    name_from_outside(&rig, "mini");
    assert_field_shows("mini");
}

#[test]
fn a_new_name_stays_when_the_field_is_left_without_typing() {
    type Leave = fn(&Rig);
    let ways: [Leave; 2] = [leave_the_field, |rig| {
        rig.press(Key::Return.into());
        leave_the_field(rig);
    }];
    for leave in ways {
        let rig = Rig::new("names-own-untouched", TWO_MACHINES);
        rig.click(FIELD_X, OWN_Y);
        name_from_outside(&rig, "office");
        leave(&rig);
        assert_eq!(rig.stored().name.as_deref(), Some("office"));
        assert_eq!(rig.sync.applied.borrow().len(), 1);
        assert_field_shows("office");
    }
}

#[test]
fn a_name_longer_than_the_field_shows_its_typed_end() {
    let rig = Rig::new("names-own-long", TWO_MACHINES);
    rig.click(FIELD_X, OWN_Y);
    rig.type_text(&"i".repeat(100));
    let before = field();
    rig.type_text("W");
    assert!(before != field());
}

#[test]
fn a_typed_name_outlives_the_one_that_came_meanwhile() {
    let rig = Rig::new("names-own-typed", TWO_MACHINES);
    rig.click(FIELD_X, OWN_Y);
    rig.press(Key::End.into());
    rig.type_text("2");
    name_from_outside(&rig, "office");
    rig.type_text("3");
    leave_the_field(&rig);
    assert_eq!(rig.stored().name.as_deref(), Some("pc23"));
    assert_field_shows("pc23");
}

#[test]
fn a_letter_typed_and_erased_does_not_bring_the_old_name_back() {
    type Meanwhile = fn(&Rig);
    let orders: [Meanwhile; 2] = [
        |rig| {
            rig.press(Key::Backspace.into());
            name_from_outside(rig, "office");
        },
        |rig| {
            name_from_outside(rig, "office");
            rig.press(Key::Backspace.into());
        },
    ];
    for erased_and_renamed in orders {
        let rig = Rig::new("names-own-erased", TWO_MACHINES);
        rig.click(FIELD_X, OWN_Y);
        rig.press(Key::End.into());
        rig.type_text("2");
        erased_and_renamed(&rig);
        leave_the_field(&rig);
        assert_eq!(rig.stored().name.as_deref(), Some("office"));
        assert_field_shows("office");
    }
}

#[test]
fn a_refused_name_stays_for_a_fix_though_another_came_meanwhile() {
    let rig = Rig::new("names-own-refused", TWO_MACHINES);
    rig.click(FIELD_X, OWN_Y);
    rig.press(Key::End.into());
    rig.type_text("/");
    name_from_outside(&rig, "office");
    rig.press(Key::Return.into());
    assert_eq!(rig.status_line(), refused("This name cannot be used"));
    rig.press(Key::Backspace.into());
    rig.type_text("2");
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name.as_deref(), Some("pc2"));
}

#[test]
fn escape_brings_the_present_name_back() {
    let rig = Rig::new("names-own-escape", TWO_MACHINES);
    rig.click(FIELD_X, OWN_Y);
    rig.type_text("2");
    rig.press(Key::Escape.into());
    leave_the_field(&rig);
    assert!(rig.sync.applied.borrow().is_empty());
    assert_field_shows("pc");
}

#[test]
fn a_refused_name_stays_for_a_fix_after_enter_and_gives_way_to_the_old_one_after_that() {
    let rig = Rig::new("machines-name", "[sync]\nname = \"pc\"\n");
    let y = find_row_y(PAGE_Y.0, PAGE_Y.1, |y| {
        rig.click(FIELD_X, y);
        rig.press('/'.into());
        rig.press(Key::Return.into());
        rig.status_line() == refused("This name cannot be used")
    })
    .expect("the name field takes text");
    rig.press(Key::Backspace.into());
    rig.type_text("2");
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name.as_deref(), Some("pc2"));

    rig.press('/'.into());
    rig.press(Key::Return.into());
    rig.click(FIELD_X, y + 60.0);
    assert_eq!(rig.stored().name.as_deref(), Some("pc2"));
    rig.click(FIELD_X, y);
    rig.press(Key::End.into());
    rig.press(Key::Backspace.into());
    rig.press(Key::Return.into());
    assert_eq!(rig.stored().name.as_deref(), Some("pc"));
}
