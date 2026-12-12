use chrono::TimeZone;

use super::*;
use crate::session::{Provider, SessionEvent};
use crate::turn::TurnEvent;

fn at(minute: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 10, minute, 0).unwrap()
}

fn session_with(lane: Lane, events: &[TurnEvent]) -> Session {
    let mut session = Session::new(Provider::Codex, "s1".to_string());
    for event in events {
        session.apply_event(SessionEvent::Turn {
            lane: lane.clone(),
            event: *event,
        });
    }
    session
}

#[test]
fn a_session_is_stale_when_idle_and_last_active_before_the_cut() {
    let child = Lane::Child("c1".to_string());
    let rows: [(&str, Session, bool); 5] = [
        ("no activity", session_with(Lane::Main, &[]), true),
        (
            "closed before the cut",
            session_with(
                Lane::Main,
                &[TurnEvent::Open(at(0)), TurnEvent::Close(at(1))],
            ),
            true,
        ),
        (
            "closed after the cut",
            session_with(
                Lane::Main,
                &[TurnEvent::Open(at(0)), TurnEvent::Close(at(6))],
            ),
            false,
        ),
        (
            "running since before the cut",
            session_with(Lane::Main, &[TurnEvent::Open(at(0))]),
            false,
        ),
        (
            "side lane running",
            session_with(child, &[TurnEvent::Open(at(0))]),
            false,
        ),
    ];
    for (name, session, stale) in rows {
        assert_eq!(session.is_stale(at(5), at(7)), stale, "{name}");
    }
}
