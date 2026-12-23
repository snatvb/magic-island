use super::*;

const SECONDS_BETWEEN_QUESTIONS: usize = 10;

fn unfinished_usage() -> UsageParts {
    UsageParts {
        complete: false,
        ..mac_usage()
    }
}

fn questions_each_second(desk: &Desk, seconds: usize) -> Vec<usize> {
    let ask_count = |_| {
        advance_time(SECOND);
        desk.asked().len()
    };
    (0..seconds).map(ask_count).collect()
}

fn one_at_the_end() -> Vec<usize> {
    let mut questions = vec![0; SECONDS_BETWEEN_QUESTIONS];
    questions[SECONDS_BETWEEN_QUESTIONS - 1] = 1;
    questions
}

#[test]
fn a_connected_machine_is_asked_again_until_its_answer_is_complete() {
    let desk = Desk::with_own(vec![on("mac"), on("nas")]);
    desk.answer("nas", small_usage(1.0));
    assert_eq!(desk.asked(), [UsagePeriod::Days7]);
    for _ in 0..2 {
        assert_eq!(
            questions_each_second(&desk, SECONDS_BETWEEN_QUESTIONS),
            one_at_the_end()
        );
    }
    desk.answer("mac", unfinished_usage());
    assert_eq!(
        questions_each_second(&desk, SECONDS_BETWEEN_QUESTIONS),
        one_at_the_end()
    );
    desk.answer("mac", mac_usage());
    let long = 3 * SECONDS_BETWEEN_QUESTIONS;
    assert_eq!(questions_each_second(&desk, long), vec![0; long]);
}

#[test]
fn a_machine_that_is_not_connected_is_not_asked_again() {
    let desk = Desk::with_own(vec![on("mac")]);
    desk.answer("mac", unfinished_usage());
    desk.asked();
    desk.tell(vec![off("mac")]);
    let long = 2 * SECONDS_BETWEEN_QUESTIONS;
    assert_eq!(questions_each_second(&desk, long), vec![0; long]);
}

#[test]
fn a_new_request_starts_the_ten_seconds_anew() {
    let desk = Desk::with_own(vec![on("mac")]);
    questions_each_second(&desk, SECONDS_BETWEEN_QUESTIONS - 1);
    desk.panel.refresh();
    deliver(&desk.handle, report());
    assert_eq!(desk.asked(), [UsagePeriod::Days7]);
    assert_eq!(
        questions_each_second(&desk, SECONDS_BETWEEN_QUESTIONS),
        one_at_the_end()
    );
}

#[test]
fn a_complete_answer_takes_the_place_of_the_unfinished_one() {
    let desk = Desk::waiting(vec![on("mac")]);
    let own = UsageReport {
        complete: true,
        ..report()
    };
    deliver(&desk.handle, own);
    desk.answer("mac", unfinished_usage());
    assert_eq!(desk.total(), "≥$7,013.14");
    desk.state().set_scroll_y(120.0);
    desk.answer("mac", mac_usage());
    assert_eq!(desk.total(), "$7,013.14");
    assert_eq!(desk.state().get_scroll_y(), 120.0);
    assert!(desk.body_shown());
}
