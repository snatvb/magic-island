use std::time::Duration;

use super::{EndedLink, Failure, Pauses};
use crate::hub::Trouble;
use crate::{HubTimings, LinkEnd, LinkTimings};

const STEADY: Duration = Duration::from_secs(30);
const REFUSED: u64 = 60;

fn pauses() -> Pauses {
    Pauses::new(HubTimings {
        refused: Duration::from_secs(REFUSED),
        ..HubTimings::default()
    })
}

fn unreachable() -> Failure {
    Failure::Link(LinkEnd::Silent)
}

#[test]
fn default_timings() {
    let timings = HubTimings::default();
    assert_eq!(timings.retry, [1, 2, 5, 10, 30].map(Duration::from_secs));
    let others = [timings.connect, timings.refused, timings.steady];
    assert_eq!(others, [5, 30, 30].map(Duration::from_secs));
}

#[test]
fn default_timings_of_a_link() {
    let timings = LinkTimings::default();
    let limits = [timings.greeting, timings.ping, timings.silence];
    assert_eq!(limits, [5, 5, 15].map(Duration::from_secs));
}

#[test]
fn pauses_grow_to_the_last_value_and_stay_there() {
    let mut pauses = pauses();
    let taken = [(); 7].map(|()| pauses.after_failure(&unreachable()).as_secs());
    assert_eq!(taken, [1, 2, 5, 10, 30, 30, 30]);
}

#[test]
fn only_a_steady_link_starts_the_pauses_again() {
    let mut pauses = pauses();
    let just_short = STEADY - Duration::from_millis(1);
    let lives = [just_short, just_short, STEADY, just_short];
    let taken = lives.map(|lived| {
        let ended = EndedLink {
            lived,
            we_asked_for_a_new_look: false,
        };
        pauses.after_link(&ended).as_secs()
    });
    assert_eq!(taken, [1, 2, 1, 2]);
}

#[test]
fn a_machine_that_cannot_fit_gets_the_long_pause() {
    for (failure, pause) in [
        (Failure::Link(LinkEnd::OtherVersion(2)), REFUSED),
        (Failure::Link(LinkEnd::SameName), REFUSED),
        (Failure::Link(LinkEnd::Closed), 1),
        (Failure::NoAddress, 1),
    ] {
        let taken = pauses().after_failure(&failure).as_secs();
        assert_eq!(taken, pause, "{failure}");
    }
}

#[test]
fn trouble_is_news_until_it_repeats_and_again_when_it_is_over() {
    let mut trouble = Trouble::default();
    let news = ["asleep", "asleep", "refused", "asleep"].map(|reason| trouble.is_news(reason));
    assert_eq!(news, [true, false, true, true]);
    trouble.over();
    assert!(trouble.is_news("asleep"));
}
