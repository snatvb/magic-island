use super::*;
use slint::private_unstable_api::re_exports::{
    AccessibilityAction, AccessibleRole, AccessibleStringProperty, ItemRc, WindowInner,
};
use std::ops::Range;

mod own;

const NAME_X: f32 = 270.0;
const PENCIL_X: f32 = 328.0;
const PENCIL_COLUMNS: Range<usize> = 318..338;
const MAC_NAME_Y: f32 = 268.0;
const NAS_NAME_Y: f32 = 329.0;
const EMPTY_PLACE: (f32, f32) = (300.0, 60.0);
const NAME_COLUMNS: Range<usize> = 256..600;
const NAME_LINES: Range<usize> = 258..279;
const EMPTY_SPOT_OF_THE_CARD: usize = 300 * SIZE.0 as usize + 250;
const LINKS_START: usize = 614 - NAME_COLUMNS.start;
const PENCIL_GAP_PX: usize = 7;
const PENCIL_PX: usize = 13;

fn page() -> Vec<slint::Rgb8Pixel> {
    render_last_window_to_buffer(SIZE.0, SIZE.1)
}

fn part_of(page: &[slint::Rgb8Pixel], lines: Range<usize>, columns: Range<usize>) -> Vec<u8> {
    let line = |y: usize| {
        let start = y * SIZE.0 as usize;
        &page[start + columns.start..start + columns.end]
    };
    let pixels = lines.flat_map(line);
    pixels.map(|pixel| pixel.r.max(pixel.g)).collect()
}

fn named(name: &str, takes_name: bool, last_change: Option<Instant>) -> LinkStatus {
    LinkStatus::Connected {
        name: name.to_string(),
        icon: MachineIcon::Server,
        takes_icon: true,
        takes_name,
        renaming_to: None,
        last_change,
    }
}

fn status_of(mac: LinkStatus) -> HubStatus {
    HubStatus {
        machines: vec![linked("mac", mac), linked("nas", named("nas", false, None))],
        listener: ListenerStatus::Off,
    }
}

fn rig_with(name: &str, mac: LinkStatus) -> Rig {
    Rig::with_status(name, TWO_MACHINES, Some(status_of(mac)))
}

fn renamable(name: &str) -> Rig {
    rig_with(name, named("MacBook", true, None))
}

fn relink_mac(rig: &Rig, mac: LinkStatus) {
    *rig.sync.status.borrow_mut() = Some(status_of(mac));
    for _the_refresh_and_the_fade_after_it in 0..2 {
        advance_time(SECOND);
        page();
    }
}

fn type_and_enter(rig: &Rig, text: &str) {
    rig.type_text(text);
    rig.press(Key::Return.into());
    advance_time(SECOND);
}

fn page_after_a_click_beside(rig: &Rig) -> Vec<slint::Rgb8Pixel> {
    rig.click(EMPTY_PLACE.0, EMPTY_PLACE.1);
    advance_time(SECOND);
    page()
}

fn wished_names(rig: &Rig) -> Vec<(String, String)> {
    let wished = rig.sync.wished.borrow_mut().split_off(0).into_iter();
    let names = wished.map(|(host, wish)| match wish {
        MachineWish::Name(name) => (host, name),
        MachineWish::Icon(icon) => panic!("an icon was wished: {icon:?}"),
    });
    names.collect()
}

fn mac_asked_for(name: &str) -> Vec<(String, String)> {
    vec![("mac".to_string(), name.to_string())]
}

fn inked_columns(ink: &[u8], ground: u8) -> Vec<usize> {
    let width = NAME_COLUMNS.len();
    let is_inked = |x: &usize| {
        ink.iter()
            .skip(*x)
            .step_by(width)
            .any(|pixel| *pixel != ground)
    };
    (0..width).filter(is_inked).collect()
}

fn name_line(takes_name: bool, name: &str) -> Vec<usize> {
    let scratch = format!("names-line-{takes_name}");
    let rig = rig_with(&scratch, named(name, takes_name, None));
    let ground = page()[EMPTY_SPOT_OF_THE_CARD];
    drop(rig);
    inked_columns(&part_of(&page(), NAME_LINES, NAME_COLUMNS), ground.r)
}

#[test]
fn a_pencil_stands_after_the_name_only_while_the_machine_takes_names() {
    let name_alone = name_line(false, "MacBook");
    let with_pencil = name_line(true, "MacBook");
    let name_end = name_alone[name_alone.len() - 1];
    assert_eq!(with_pencil[..name_alone.len()], name_alone);
    let pencil = &with_pencil[name_alone.len()..];
    assert!(pencil.len() > PENCIL_PX / 2, "{pencil:?}");
    let gap = pencil[0] - name_end;
    assert!((PENCIL_GAP_PX..PENCIL_GAP_PX + 4).contains(&gap), "{gap}");
    assert!(pencil[pencil.len() - 1] - name_end <= PENCIL_GAP_PX + PENCIL_PX + 2);
}

#[test]
fn a_long_name_gives_way_to_the_pencil_and_the_links() {
    const LONG: &str = "averyveryverylongsinglewordnameofmyworkstation01averyveryverylong";
    let elided = name_line(false, LONG);
    let with_pencil = name_line(true, LONG);
    let end = |columns: &[usize]| columns[columns.len() - 1];
    assert!(end(&elided) < LINKS_START, "{elided:?}");
    assert!(end(&with_pencil) < LINKS_START, "{with_pencil:?}");
    let breaks = |columns: &[usize]| {
        columns
            .windows(2)
            .filter(|pair| pair[1] - pair[0] >= PENCIL_GAP_PX)
            .count()
    };
    assert_eq!((breaks(&elided), breaks(&with_pencil)), (0, 1));
}

#[test]
fn a_name_typed_over_the_old_one_is_asked_for_by_enter() {
    for x in [NAME_X, PENCIL_X] {
        let rig = renamable("names-enter");
        let at_rest = page();
        rig.click(x, MAC_NAME_Y);
        assert!(at_rest != page());
        type_and_enter(&rig, " mini ");
        assert_eq!(wished_names(&rig), mac_asked_for("mini"));
        assert_eq!(rig.status_line(), (String::new(), true));
        assert!(at_rest == page_after_a_click_beside(&rig));
        type_and_enter(&rig, "later");
        assert!(wished_names(&rig).is_empty());
        assert!(rig.sync.applied.borrow().is_empty());
    }
}

#[test]
fn the_pencil_is_brighter_under_the_pointer() {
    let rig = renamable("names-hover");
    let brightest_with_pointer_at = |x, y| {
        let position = slint::LogicalPosition::new(x, y);
        let moved = WindowEvent::PointerMoved { position };
        rig.window.window().dispatch_event(moved);
        advance_time(SECOND);
        let pencil = part_of(&page(), NAME_LINES, PENCIL_COLUMNS);
        pencil.into_iter().max()
    };
    let at_rest = brightest_with_pointer_at(1.0, 1.0);
    assert!(brightest_with_pointer_at(NAME_X, MAC_NAME_Y) > at_rest);
    assert_eq!(brightest_with_pointer_at(1.0, 1.0), at_rest);
}

#[test]
fn enter_without_a_change_closes_the_field() {
    let rig = renamable("names-same");
    let at_rest = page();
    rig.click(NAME_X, MAC_NAME_Y);
    type_and_enter(&rig, "");
    assert_eq!(wished_names(&rig), mac_asked_for("MacBook"));
    assert!(at_rest == page_after_a_click_beside(&rig));
}

#[test]
fn a_machine_that_takes_no_names_has_no_field() {
    let rig = renamable("names-older");
    rig.click(NAME_X, NAS_NAME_Y);
    type_and_enter(&rig, "x");
    relink_mac(&rig, named("MacBook", false, None));
    rig.click(NAME_X, MAC_NAME_Y);
    type_and_enter(&rig, "x");
    assert!(wished_names(&rig).is_empty());
}

#[test]
fn a_refused_name_stays_in_the_field_and_the_status_says_why() {
    const NOT_A_NAME: &str = "This name cannot be used";
    use WishRefusal::{NotReachable, Taken};
    for (typed, refusal, status, asked) in [
        ("a/b", None, NOT_A_NAME, vec![]),
        ("  ", None, NOT_A_NAME, vec![]),
        (
            "nas",
            Some(Taken),
            "nas is already the name of another machine",
            mac_asked_for("nas"),
        ),
        (
            "x",
            Some(NotReachable),
            "This machine is not connected",
            mac_asked_for("x"),
        ),
    ] {
        let rig = renamable("names-refused");
        rig.click(NAME_X, MAC_NAME_Y);
        rig.sync.refusal.set(refusal);
        type_and_enter(&rig, typed);
        assert_eq!(rig.status_line(), refused(status), "{typed}");
        assert_eq!(wished_names(&rig), asked, "{typed}");

        rig.sync.refusal.set(None);
        for _ in typed.chars() {
            rig.press(Key::Backspace.into());
        }
        type_and_enter(&rig, "mini");
        assert_eq!(wished_names(&rig), mac_asked_for("mini"), "{typed}");
        assert_eq!(rig.status_line(), (String::new(), true), "{typed}");
    }
}

#[test]
fn what_was_not_confirmed_is_never_sent() {
    type Leave = fn(&Rig);
    let ways: [(&str, Leave); 3] = [
        ("escape", |rig| {
            rig.press(Key::Escape.into());
            advance_time(SECOND);
            page_after_a_click_beside(rig);
        }),
        ("a click beside", |rig| {
            rig.click(EMPTY_PLACE.0, EMPTY_PLACE.1);
        }),
        ("the own name field", |rig| rig.click(FIELD_X, 218.0)),
    ];
    for (way, leave) in ways {
        let rig = renamable("names-left");
        rig.click(NAME_X, MAC_NAME_Y);
        rig.type_text("mini");
        leave(&rig);
        advance_time(SECOND);
        let row = |page: &[slint::Rgb8Pixel]| part_of(page, NAME_LINES, NAME_COLUMNS);
        let after = row(&page());
        type_and_enter(&rig, "");
        assert!(wished_names(&rig).is_empty(), "{way}");
        drop(rig);
        let _at_rest = renamable("names-left");
        assert!(after == row(&page()), "{way}");
    }
}

#[test]
fn the_keyboard_stays_on_the_name_after_the_field_is_closed_by_a_key() {
    for closer in [Key::Return, Key::Escape] {
        let rig = renamable("names-focus-back");
        rig.click(NAME_X, MAC_NAME_Y);
        rig.press(closer.into());
        page();
        wished_names(&rig);
        rig.press(Key::Space.into());
        page();
        type_and_enter(&rig, "mini");
        assert_eq!(wished_names(&rig), mac_asked_for("mini"));
    }
}

#[test]
fn a_refresh_of_the_row_keeps_the_typed_text_and_the_cursor() {
    let rig = renamable("names-refresh");
    rig.click(NAME_X, MAC_NAME_Y);
    rig.type_text("mni");
    rig.press(Key::LeftArrow.into());
    rig.press(Key::LeftArrow.into());
    relink_mac(&rig, named("MacBook 2", true, Some(Instant::now())));
    assert!(rig.machines()[0].1.contains("last change"));
    type_and_enter(&rig, "i");
    assert_eq!(wished_names(&rig), mac_asked_for("mini"));
}

#[test]
fn the_field_closes_when_its_machine_leaves() {
    let rig = renamable("names-leaves");
    rig.click(NAME_X, MAC_NAME_Y);
    rig.type_text("mini");
    relink_mac(&rig, LinkStatus::Waiting);
    relink_mac(&rig, named("MacBook", true, None));
    type_and_enter(&rig, "x");
    assert!(wished_names(&rig).is_empty());
}

#[test]
fn the_field_closes_when_another_machine_takes_its_row() {
    let rig = renamable("names-moved");
    if let Some(status) = rig.sync.status.borrow_mut().as_mut() {
        status.machines[1].link = named("nas", true, None);
    }
    advance_time(SECOND);
    rig.click(NAME_X, MAC_NAME_Y);
    rig.state().invoke_machine_removed("mac".into());
    advance_time(SECOND);
    page();
    type_and_enter(&rig, "x");
    assert!(wished_names(&rig).is_empty());
}

#[test]
fn the_name_is_reached_and_opened_by_the_keyboard() {
    for opener in [Key::Return, Key::Space] {
        let rig = renamable("names-keyboard");
        rig.click(FIELD_X, 218.0);
        rig.press(Key::Tab.into());
        page();
        rig.press(opener.into());
        page();
        type_and_enter(&rig, "mini");
        assert_eq!(wished_names(&rig), mac_asked_for("mini"));
        assert_eq!(rig.stored().name.as_deref(), Some("pc"));
    }
}

fn rename_buttons(item: &ItemRc, found: &mut Vec<(ItemRc, String, bool)>) {
    let said = |what| item.accessible_string_property(what);
    let label = said(AccessibleStringProperty::Label).unwrap_or_default();
    if item.accessible_role() == AccessibleRole::Button && label.starts_with("Rename ") {
        let is_enabled = said(AccessibleStringProperty::Enabled).as_deref() == Some("true");
        found.push((item.clone(), label.to_string(), is_enabled));
    }
    let mut child = item.first_child();
    while let Some(item) = child {
        rename_buttons(&item, found);
        child = item.next_sibling();
    }
}

#[test]
fn a_screen_reader_sees_the_name_as_a_button_and_can_press_it() {
    let rig = renamable("names-reader");
    let root = WindowInner::from_pub(rig.window.window()).component();
    let mut buttons = Vec::new();
    rename_buttons(&ItemRc::new(root, 0), &mut buttons);
    let said: Vec<(&str, bool)> = buttons
        .iter()
        .map(|(_, label, is_enabled)| (label.as_str(), *is_enabled))
        .collect();
    assert_eq!(said, [("Rename MacBook", true), ("Rename nas", false)]);
    for (button, ..) in buttons.iter().rev() {
        button.accessible_action(&AccessibilityAction::Default);
        page();
    }
    type_and_enter(&rig, "mini");
    assert_eq!(wished_names(&rig), mac_asked_for("mini"));
}
