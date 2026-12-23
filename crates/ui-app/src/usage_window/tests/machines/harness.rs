use super::*;

#[test]
fn the_chosen_harness_stays_when_the_order_of_agents_changes() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.state().invoke_breakdown_harness_chosen(2);
    let chosen = || {
        let names = desk.state().get_breakdown_harnesses();
        let index = desk.state().get_breakdown_harness_index();
        names.row_data(index as usize).unwrap().to_string()
    };
    assert_eq!(chosen(), "OpenCode");
    desk.answer("mac", mac_usage());
    assert_eq!(chosen(), "OpenCode");
    assert_eq!(desk.state().get_breakdown_harness_index(), 3);
    choose(&desk, 2);
    assert_eq!(chosen(), "All");
}

fn chosen_harness(desk: &Desk) -> String {
    let names = desk.state().get_breakdown_harnesses();
    let index = desk.state().get_breakdown_harness_index();
    names.row_data(index as usize).unwrap().to_string()
}

fn filtered_by_codex() -> Desk {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    desk.state().invoke_breakdown_harness_chosen(2);
    assert_eq!(chosen_harness(&desk), "Codex");
    assert_eq!(desk.breakdown_labels(), ["gpt"]);
    desk
}

fn refresh_up_to_the_own_report(desk: &Desk) {
    desk.panel.refresh();
    deliver(&desk.handle, report());
    assert_eq!(chosen_harness(desk), "All");
    assert_eq!(desk.breakdown_labels(), ["opus", "qwen"]);
}

#[test]
fn a_harness_only_the_other_machine_has_comes_back_with_its_report() {
    let desk = filtered_by_codex();
    refresh_up_to_the_own_report(&desk);
    desk.answer("mac", mac_usage());
    assert_eq!(chosen_harness(&desk), "Codex");
    assert_eq!(desk.breakdown_labels(), ["gpt"]);
}

#[test]
fn a_harness_chosen_meanwhile_replaces_the_one_that_is_away() {
    for (index, expected) in [(0, "All"), (2, "OpenCode")] {
        let desk = filtered_by_codex();
        refresh_up_to_the_own_report(&desk);
        desk.state().invoke_breakdown_harness_chosen(index);
        desk.answer("mac", mac_usage());
        assert_eq!(chosen_harness(&desk), expected);
    }
}

#[test]
fn a_new_window_starts_without_a_harness() {
    let desk = filtered_by_codex();
    let reopened = open_window();
    desk.panel.attach(&reopened);
    state(&reopened).set_period(period_index(UsagePeriod::Days7));
    desk.panel.open(&reopened);
    deliver(&desk.handle, report());
    desk.answer("mac", mac_usage());
    assert_eq!(state(&reopened).get_breakdown().row_count(), 3);
    assert_eq!(state(&reopened).get_breakdown_harness_index(), 0);
}
