use super::*;

const ADDRESS: &str = "100.64.0.5";

fn at_address(link: LinkStatus) -> MachineStatus {
    MachineStatus {
        host: ADDRESS.to_string(),
        link,
        build: None,
    }
}

fn mac_at_address() -> MachineStatus {
    at_address(on("mac").link)
}

#[test]
fn a_connected_host_wins_over_a_dead_one_of_the_same_name() {
    for machines in [
        vec![off("mac"), mac_at_address()],
        vec![mac_at_address(), off("mac")],
    ] {
        let desk = Desk::with_own(machines);
        assert_eq!(desk.asked(), [UsagePeriod::Days7]);
        assert_eq!(desk.options(), ["All", "work-pc", "mac"]);
        assert_eq!(desk.without(), "");
        desk.answer("mac", mac_usage());
        assert_eq!(desk.total(), "≥$7,013.14");
    }
}

#[test]
fn the_choice_and_the_report_go_to_the_host_that_connects() {
    let desk = Desk::with_own(vec![mac_at_address(), off("mac")]);
    desk.answer("mac", mac_usage());
    choose(&desk, 2);
    for machines in [
        vec![at_address(LinkStatus::Waiting), on("mac")],
        vec![mac_at_address(), off("mac")],
    ] {
        desk.tell(machines);
        advance_time(SECOND);
        assert_eq!(desk.options(), ["All", "work-pc", "mac"]);
        assert_eq!(desk.state().get_machine_index(), 2);
        assert!(desk.body_shown());
        assert_eq!(desk.total(), "$1,402.63");
    }
}

#[test]
fn a_machine_that_left_stays_under_the_host_it_was_known_by() {
    let desk = Desk::with_own(vec![off("mac"), mac_at_address()]);
    desk.answer("mac", mac_usage());
    desk.tell(vec![off("mac"), at_address(LinkStatus::Waiting)]);
    for _ in 0..2 {
        advance_time(SECOND);
        assert_eq!(desk.options(), ["All", "work-pc", "mac"]);
        assert_eq!(desk.total(), "≥$7,013.14");
        assert_eq!(desk.without(), "");
    }
}

#[test]
fn a_renamed_machine_stays_chosen_with_its_report() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    choose(&desk, 2);
    let mut renamed = on("attic");
    renamed.host = "mac".to_string();
    desk.tell(vec![renamed]);
    advance_time(SECOND);
    assert_eq!(desk.options(), ["All", "work-pc", "attic"]);
    assert_eq!(desk.state().get_machine_index(), 2);
    assert_eq!(desk.total(), "$1,402.63");
}

#[test]
fn the_rows_of_a_removed_machine_leave_the_breakdown() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    assert_eq!(desk.breakdown_labels(), ["opus", "gpt", "qwen"]);
    desk.tell(Vec::new());
    advance_time(SECOND);
    assert_eq!(desk.breakdown_labels(), ["opus", "qwen"]);
}
