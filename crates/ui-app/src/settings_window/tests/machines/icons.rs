use super::*;
use magic_island_settings::Choice;

const BUTTON_X: f32 = 222.0;
const OWN_Y: f32 = 217.0;
const MAC_Y: f32 = 277.0;
const NAS_Y: f32 = 339.0;
const ICON_X: f32 = 216.0;
const HALF_ICON_PX: usize = 8;
const COLUMNS: usize = 8;
const FIRST_ICON_X: f32 = 218.0;
const LIST_BELOW_BUTTON_PX: f32 = 41.0;
const ICON_STEP_PX: f32 = 30.0;
const BELOW_THE_ICON_PX: f32 = 11.0;

fn icon_place(button_y: f32, icon: MachineIcon) -> (f32, f32) {
    let index = usize::from(icon.index());
    let step = |cells: usize| ICON_STEP_PX * cells as f32;
    (
        FIRST_ICON_X + step(index % COLUMNS),
        button_y + LIST_BELOW_BUTTON_PX + step(index / COLUMNS),
    )
}

fn page() -> Vec<slint::Rgb8Pixel> {
    render_last_window_to_buffer(SIZE.0, SIZE.1)
}

fn ink_of_the_icon(button_y: f32) -> Vec<slint::Rgb8Pixel> {
    let page = page();
    let lines = button_y as usize - HALF_ICON_PX..button_y as usize + HALF_ICON_PX;
    let left = ICON_X as usize - HALF_ICON_PX;
    let line = |y: usize| {
        let start = y * SIZE.0 as usize + left;
        page[start..start + 2 * HALF_ICON_PX].to_vec()
    };
    lines.flat_map(line).collect()
}

fn opens_a_list(rig: &Rig, button_y: f32) -> bool {
    let before = page();
    rig.click(BUTTON_X, button_y);
    before != page()
}

fn choose(rig: &Rig, button_y: f32, icon: MachineIcon) {
    let (x, y) = icon_place(button_y, icon);
    rig.click(x, y);
}

fn shown_icons(rig: &Rig) -> Vec<String> {
    let rows = rig.state().get_machines();
    rows.iter().map(|row| row.icon.to_string()).collect()
}

fn relink_mac(rig: &Rig, link: LinkStatus) {
    if let Some(status) = rig.sync.status.borrow_mut().as_mut() {
        status.machines[0].link = link;
    }
    for _the_refresh_and_the_fade_after_it in 0..2 {
        advance_time(SECOND);
        page();
    }
}

#[test]
fn the_list_offers_every_icon_with_its_label() {
    let rig = Rig::new("icons-offered", TWO_MACHINES);
    let offered: Vec<(String, String)> = rig
        .state()
        .get_machine_icons()
        .iter()
        .map(|icon| (icon.word.to_string(), icon.label.to_string()))
        .collect();
    let known: Vec<(String, String)> = MachineIcon::ALL
        .iter()
        .map(|icon| (icon.word().to_string(), icon.label().to_string()))
        .collect();
    assert_eq!(offered, known);
}

#[test]
fn an_icon_chosen_for_this_machine_is_saved_applied_and_shown() {
    let rig = Rig::with_status("icons-own", TWO_MACHINES, mac_connected_nas_failed());
    for icon in MachineIcon::ALL.iter().copied() {
        assert!(opens_a_list(&rig, OWN_Y));
        choose(&rig, OWN_Y, icon);
        assert_eq!(rig.stored().icon, Some(icon));
        assert_eq!(rig.view().icon, icon.word());
        let applied = rig.sync.applied.borrow().last().cloned();
        assert_eq!(applied, Some(rig.stored()));
    }
    assert!(rig.sync.wished.borrow().is_empty());
}

#[test]
fn an_icon_chosen_for_another_machine_is_wished_there_and_changes_nothing_here() {
    let rig = Rig::with_status("icons-other", TWO_MACHINES, mac_connected_nas_failed());
    for icon in [MachineIcon::Cloud, MachineIcon::Laptop] {
        assert!(opens_a_list(&rig, MAC_Y));
        choose(&rig, MAC_Y, icon);
        let wished = rig.sync.wished.borrow_mut().pop();
        assert_eq!(wished, Some(("mac".to_string(), MachineWish::Icon(icon))));
    }
    assert_eq!(rig.stored().icon, None);
    assert!(rig.sync.applied.borrow().is_empty());
}

#[test]
fn a_machine_that_cannot_take_an_icon_has_no_list() {
    let rig = Rig::with_status("icons-older", TWO_MACHINES, mac_connected_nas_failed());
    assert!(!opens_a_list(&rig, NAS_Y));
    relink_mac(
        &rig,
        LinkStatus::Connected {
            name: "MacBook".to_string(),
            icon: MachineIcon::Laptop,
            takes_icon: false,
            takes_name: false,
            renaming_to: None,
            last_change: None,
        },
    );
    assert!(!opens_a_list(&rig, MAC_Y));
}

#[test]
fn an_open_list_closes_when_its_machine_leaves() {
    let rig = Rig::with_status("icons-leaves", TWO_MACHINES, mac_connected_nas_failed());
    assert!(opens_a_list(&rig, MAC_Y));
    relink_mac(&rig, LinkStatus::Waiting);
    choose(&rig, MAC_Y, MachineIcon::Cloud);
    assert!(rig.sync.wished.borrow().is_empty());
}

#[test]
fn the_icon_and_the_name_wished_by_another_machine_are_saved_and_applied_at_once() {
    let rig = Rig::new("icons-wished", TWO_MACHINES);
    *rig.sync.wishes.borrow_mut() = Wishes {
        icon: Some(MachineIcon::Cloud),
        name: Some("office".to_string()),
        update: None,
    };
    for _ in 0..2 {
        rig.panel.keep_shared();
        assert_eq!(rig.stored().icon, Some(MachineIcon::Cloud));
        assert_eq!(rig.stored().name.as_deref(), Some("office"));
        assert_eq!(rig.view().icon, MachineIcon::Cloud.word());
        assert_eq!(rig.view().name, "office");
        assert_eq!(*rig.sync.applied.borrow(), [rig.stored()]);
    }
}

#[test]
fn the_shown_icon_is_stored_by_a_click_only_while_it_was_never_chosen() {
    let rig = Rig::new("icons-same", TWO_MACHINES);
    let usual = rig.stored().shown_icon();
    assert_eq!(rig.stored().icon, None);
    assert_eq!(rig.view().icon, usual.word());
    for _ in 0..2 {
        rig.state().invoke_machine_icon_chosen(usual.word().into());
        assert_eq!(rig.stored().icon, Some(usual));
        assert_eq!(rig.sync.applied.borrow().len(), 1);
    }
}

#[test]
fn a_machine_keeps_its_last_icon_while_it_is_away() {
    let rig = Rig::with_status("icons-rows", TWO_MACHINES, mac_connected_nas_failed());
    assert_eq!(shown_icons(&rig), ["laptop", ""]);
    relink_mac(&rig, LinkStatus::Waiting);
    assert_eq!(shown_icons(&rig), ["laptop", ""]);
}

#[test]
fn the_colour_of_an_icon_tells_how_its_link_is_doing() {
    let rig = Rig::with_status("icons-colour", TWO_MACHINES, mac_connected_nas_failed());
    let is_green = |ink: &slint::Rgb8Pixel| ink.g > 150 && ink.r < 80;
    let is_red = |ink: &slint::Rgb8Pixel| ink.r > 150 && ink.g < 100;
    let has_green_and_red = || {
        let icon = ink_of_the_icon(MAC_Y);
        (icon.iter().any(is_green), icon.iter().any(is_red))
    };
    assert_eq!(has_green_and_red(), (true, false));
    let reason = "no route".to_string();
    relink_mac(&rig, LinkStatus::Failed { reason });
    assert_eq!(has_green_and_red(), (false, true));
    relink_mac(&rig, LinkStatus::Waiting);
    assert_eq!(has_green_and_red(), (false, false));
}

#[test]
fn the_look_of_the_machines_is_offered_and_dims_without_their_sessions() {
    let rig = Rig::new("icons-look", TWO_MACHINES);
    let before = render_last_window_to_buffer(SIZE.0, SIZE.1);
    rig.state().invoke_choice_changed("machines_look".into(), 1);
    rig.state().set_status("".into());
    advance_time(SECOND);
    assert!(before != render_last_window_to_buffer(SIZE.0, SIZE.1));
    for (counted, dimmed) in [(0, true), (1, false)] {
        rig.state()
            .invoke_choice_changed("machines_in_rows".into(), counted);
        assert_eq!(choice_dimmed(&rig.window, "machines_look"), dimmed);
    }
}

#[test]
fn the_button_and_the_icons_of_the_list_react_to_the_pointer() {
    let rig = Rig::new("icons-hover", TWO_MACHINES);
    let reacts_at = |(x, y): (f32, f32)| {
        let below_the_icon = (y + BELOW_THE_ICON_PX) as u32 * SIZE.0 + x as u32;
        let ground_with_pointer_at = |x, y| {
            let position = slint::LogicalPosition::new(x, y);
            let moved = WindowEvent::PointerMoved { position };
            rig.window.window().dispatch_event(moved);
            advance_time(SECOND);
            page()[below_the_icon as usize]
        };
        let away = ground_with_pointer_at(1.0, 1.0);
        assert_ne!(ground_with_pointer_at(x, y), away);
        assert_eq!(ground_with_pointer_at(1.0, 1.0), away);
    };
    reacts_at((BUTTON_X, OWN_Y));
    assert!(opens_a_list(&rig, OWN_Y));
    reacts_at(icon_place(OWN_Y, MachineIcon::Cloud));
}
