use super::*;
use magic_island_settings::{CountedMachines, MACHINES_IN_LIMITS};

#[test]
fn the_limits_of_other_machines_can_be_kept_out_of_the_panel_without_a_recount() {
    let rig = Rig::new("machines-limits", TWO_MACHINES);
    let before = render_last_window_to_buffer(SIZE.0, SIZE.1);
    let key = MACHINES_IN_LIMITS.key;
    rig.state().invoke_choice_changed(key.into(), 0);
    let stored = magic_island_store::load_settings(Some(&rig.path)).settings;
    assert_eq!(stored.machines_in_limits, CountedMachines::Own);
    assert_eq!(rig.panel.speed.choices().index_of(key), 0);
    assert_eq!(rig.sync.recounts.get(), 0);
    rig.state().set_status("".into());
    advance_time(SECOND);
    assert!(before != render_last_window_to_buffer(SIZE.0, SIZE.1));
}
