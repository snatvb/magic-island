use super::*;

#[test]
fn nobody_is_asked_or_watched_without_other_machines() {
    for (machines, asked, looks) in [
        (None, 0, 1),
        (Some(Vec::new()), 0, 1),
        (Some(vec![off("mac")]), 0, 4),
        (Some(vec![on("mac")]), 1, 4),
    ] {
        let desk = Desk::closed(machines);
        desk.panel.open(&desk.window);
        for _ in 0..3 {
            advance_time(SECOND);
        }
        assert_eq!(desk.asked().len(), asked);
        assert_eq!(desk.link.looks.get(), looks);
    }
}

#[test]
fn a_silent_machine_is_named_under_the_total() {
    for (machines, at_once, after_a_second) in [
        (vec![on("mac")], "", "Without mac"),
        (vec![off("mac")], "Without mac", "Without mac"),
        (
            vec![on("mac"), off("nas")],
            "Without nas",
            "Without mac and nas",
        ),
        (
            vec![on("mac"), on("nas"), on("tv")],
            "",
            "Without 3 machines",
        ),
    ] {
        let desk = Desk::with_own(machines);
        assert_eq!(desk.without(), at_once);
        advance_time(SECOND);
        assert_eq!(desk.without(), after_a_second);
    }
    let desk = Desk::with_own(vec![on("mac")]);
    advance_time(SECOND);
    choose(&desk, 1);
    assert_eq!(desk.without(), "");
    choose(&desk, 0);
    assert_eq!(desk.without(), "Without mac");
    desk.answer("mac", mac_usage());
    assert_eq!(desk.without(), "");
}

#[test]
fn a_chosen_machine_that_does_not_answer_leaves_the_body_empty_and_the_picker_usable() {
    let desk = Desk::with_own(vec![on("mac")]);
    choose(&desk, 2);
    assert!(desk.state().get_loading());
    advance_time(SECOND);
    assert!(!desk.state().get_loading());
    assert_eq!(desk.unanswered(), "mac has not answered");
    assert_eq!(desk.options(), ["All", "work-pc", "mac"]);
    desk.draw();
    let y = 90.0;
    let first_segment = desk.window.get_content_right() - 250.0;
    let position = slint::LogicalPosition::new(first_segment, y);
    let button = slint::platform::PointerEventButton::Left;
    let screen = desk.window.window();
    screen.dispatch_event(WindowEvent::PointerMoved { position });
    screen.dispatch_event(WindowEvent::PointerPressed { position, button });
    screen.dispatch_event(WindowEvent::PointerReleased { position, button });
    assert_eq!(desk.state().get_machine_index(), 0);
    assert!(desk.body_shown());
    choose(&desk, 2);
    desk.answer("mac", mac_usage());
    assert!(desk.body_shown());
    assert_eq!(desk.total(), "$1,402.63");
}

#[test]
fn a_chosen_machine_that_left_keeps_its_report_until_the_next_request() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", mac_usage());
    choose(&desk, 2);
    desk.tell(vec![off("mac")]);
    advance_time(SECOND);
    assert_eq!(desk.total(), "$1,402.63");
    assert!(desk.body_shown());
    desk.panel.refresh();
    deliver(&desk.handle, report());
    assert_eq!(desk.unanswered(), "mac has not answered");
    assert_eq!(desk.options(), ["All", "work-pc", "mac"]);
}

#[test]
fn a_removed_machine_and_sync_switched_off_leave_the_page_with_the_next_look() {
    for machines in [Some(vec![on("nas")]), None] {
        let desk = Desk::with_own(vec![on("mac"), on("nas")]);
        desk.answer("mac", mac_usage());
        choose(&desk, 2);
        *desk.link.machines.borrow_mut() = machines.clone();
        advance_time(SECOND);
        assert_eq!(desk.state().get_machine_index(), 0);
        assert_eq!(desk.total(), "≥$5,610.51");
        assert_eq!(desk.machine_rows(), []);
        let expected: &[&str] = match machines {
            Some(_) => &["All", "work-pc", "nas"],
            None => &[],
        };
        assert_eq!(desk.options(), expected);
        desk.answer("mac", mac_usage());
        assert_eq!(desk.total(), "≥$5,610.51");
    }
}

#[test]
fn a_machine_that_connects_later_is_asked_once_when_it_does() {
    let desk = Desk::with_own(vec![off("mac")]);
    assert_eq!(desk.asked(), []);
    desk.tell(vec![on("mac")]);
    for expected in [vec![UsagePeriod::Days7], Vec::new()] {
        advance_time(SECOND);
        assert_eq!(desk.asked(), expected);
    }
    desk.tell(vec![off("mac")]);
    advance_time(SECOND);
    desk.tell(vec![on("mac")]);
    advance_time(SECOND);
    assert_eq!(desk.asked(), [UsagePeriod::Days7]);
}

#[test]
fn machines_are_looked_at_only_while_the_usage_page_is_on_the_screen() {
    let leave: [fn(&AppWindow); 2] = [
        |window| window.set_page(Page::Compare),
        |window| window.hide().unwrap(),
    ];
    for leave in leave {
        let desk = Desk::with_own(vec![on("mac")]);
        leave(&desk.window);
        desk.link.looks.set(0);
        for _ in 0..3 {
            advance_time(SECOND);
        }
        assert_eq!(desk.link.looks.get(), 0);
        desk.window.set_page(Page::Usage);
        desk.window.show().unwrap();
        advance_time(SECOND);
        assert_eq!(desk.link.looks.get(), 0, "the timer runs on");
        desk.panel.open(&desk.window);
        advance_time(SECOND);
        assert_eq!(desk.link.looks.get(), 2);
    }
}

#[test]
fn two_hosts_of_one_machine_are_one_machine_under_its_told_name() {
    let mut other_host = on("Mac");
    other_host.host = "mac.tail.net".to_string();
    let desk = Desk::with_own(vec![on("mac"), other_host.clone()]);
    assert_eq!(desk.options(), ["All", "work-pc", "mac"]);

    let desk = Desk::with_own(vec![other_host]);
    choose(&desk, 2);
    let mut left = off("mac.tail.net");
    desk.tell(vec![left.clone()]);
    advance_time(SECOND);
    assert_eq!(desk.unanswered(), "Mac has not answered");
    left.link = LinkStatus::Failed {
        reason: "refused".to_string(),
    };
    desk.tell(vec![left]);
    advance_time(SECOND);
    assert_eq!(desk.unanswered(), "Mac has not answered");
}
