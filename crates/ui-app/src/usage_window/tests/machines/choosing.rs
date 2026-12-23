use super::*;

#[test]
fn a_chosen_machine_shows_its_own_usage_without_asking_again() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    desk.asked();
    desk.events.try_iter().for_each(drop);
    for (index, total, agents, rows) in [
        (2, "$1,402.63", vec!["Codex"], 0),
        (1, "≥$5,610.51", vec!["Claude", "OpenCode"], 0),
        (0, "≥$7,013.14", vec!["Claude", "Codex", "OpenCode"], 2),
    ] {
        choose(&desk, index);
        assert_eq!(desk.state().get_machine_index(), index);
        assert_eq!(desk.total(), total);
        assert_eq!(desk.agents(), agents);
        assert_eq!(desk.machine_rows().len(), rows);
    }
    assert_eq!(desk.asked(), []);
    assert_eq!(desk.events.try_iter().count(), 0);
}

#[test]
fn the_choice_outlives_the_window() {
    let desk = Desk::with_own(vec![on("mac")]);
    choose(&desk, 2);
    let reopened = open_window();
    desk.panel.attach(&reopened);
    state(&reopened).set_period(period_index(UsagePeriod::Days7));
    desk.panel.open(&reopened);
    assert_eq!(state(&reopened).get_machine_index(), 2);
}

#[test]
fn the_picker_is_there_while_another_machine_is_known_and_a_list_when_segments_do_not_fit() {
    let all = |others: &[&str]| -> Vec<String> {
        let names = ["All", "work-pc"].iter().chain(others);
        names.map(ToString::to_string).collect()
    };
    for (machines, options, fit) in [
        (vec![off("mac")], Vec::new(), false),
        (vec![on("mac")], all(&["mac"]), true),
        (vec![on("twelve-chars")], all(&["twelve-chars"]), true),
        (vec![on("thirteen-char")], all(&["thirteen-char"]), false),
        (vec![on("mac"), off("nas")], all(&["mac", "nas"]), false),
    ] {
        let desk = Desk::with_own(machines);
        assert_eq!(desk.options(), options);
        assert_eq!(desk.state().get_machines_fit(), fit);
    }
}
