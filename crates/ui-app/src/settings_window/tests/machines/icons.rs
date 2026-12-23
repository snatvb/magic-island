use super::*;
use magic_island_settings::Choice;

const ICONS_X: f32 = 442.0;
const ICON_STEP_PX: f32 = 30.0;
const BESIDE_THE_ICON_PX: u32 = 11;

fn icon_x(icon: MachineIcon) -> f32 {
    ICONS_X + ICON_STEP_PX * f32::from(icon.index()) + ICON_STEP_PX / 2.0
}

#[test]
fn the_buttons_offer_every_icon_with_its_label() {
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
fn a_clicked_icon_is_saved_applied_and_shown() {
    let rig = Rig::new("icons-clicked", TWO_MACHINES);
    let y = rig.click_until("the last icon", icon_x(MachineIcon::Cloud), || {
        rig.stored().icon == Some(MachineIcon::Cloud)
    });
    for icon in MachineIcon::ALL.iter().copied() {
        rig.click(icon_x(icon), y);
        assert_eq!(rig.stored().icon, Some(icon));
        assert_eq!(rig.view().icon, icon.word());
        let applied = rig.sync.applied.borrow().last().cloned();
        assert_eq!(applied, Some(rig.stored()));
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
fn only_a_connected_machine_shows_its_icon() {
    let rig = Rig::with_status("icons-rows", TWO_MACHINES, mac_connected_nas_failed());
    let rows = rig.state().get_machines();
    let icons: Vec<String> = rows.iter().map(|row| row.icon.to_string()).collect();
    assert_eq!(icons, ["laptop", ""]);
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
fn the_ground_of_an_icon_reacts_to_the_pointer() {
    let rig = Rig::new("icons-hover", TWO_MACHINES);
    let x = icon_x(MachineIcon::Cloud);
    let y = rig.click_until("the last icon", x, || rig.stored().icon.is_some());
    rig.click(icon_x(MachineIcon::Laptop), y);
    let y = y + ICON_STEP_PX / 3.0;
    let beside_the_icon = (y as u32 * SIZE.0 + x as u32 - BESIDE_THE_ICON_PX) as usize;
    let ground_with_pointer_at = |x, y| {
        let position = slint::LogicalPosition::new(x, y);
        let moved = WindowEvent::PointerMoved { position };
        rig.window.window().dispatch_event(moved);
        advance_time(SECOND);
        render_last_window_to_buffer(SIZE.0, SIZE.1)[beside_the_icon]
    };
    let away = ground_with_pointer_at(1.0, 1.0);
    assert_ne!(ground_with_pointer_at(x, y), away);
    assert_eq!(ground_with_pointer_at(1.0, 1.0), away);
}
