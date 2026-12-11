use super::*;

#[test]
fn forget_inactive_drops_only_the_stale_idle_session() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "old",
        None,
        None,
        None,
        Some(stamp("2026-11-20T10:00:00.000Z")),
        Some(stamp("2026-11-20T10:00:05.000Z")),
    ));
    store.apply_session(row(
        "running",
        None,
        None,
        None,
        Some(stamp("2026-11-25T06:19:00.000Z")),
        None,
    ));
    store.apply_answer(answer(
        "recent",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(100, 20),
        0.5,
    ));
    let before = stamp("2026-11-23T00:00:00.000Z");
    let now = stamp("2026-11-25T06:20:00.000Z");
    assert_eq!(store.forget_inactive(before, now), 1);
    let ids: Vec<&str> = store.sessions().map(|session| session.id()).collect();
    assert!(ids.contains(&"running"), "{ids:?}");
    assert!(ids.contains(&"recent"), "{ids:?}");
    assert!(!ids.contains(&"old"), "{ids:?}");
}

#[test]
fn forget_inactive_keeps_a_parent_with_a_running_child() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "p1",
        None,
        None,
        None,
        Some(stamp("2026-11-20T10:00:00.000Z")),
        Some(stamp("2026-11-20T10:00:05.000Z")),
    ));
    store.apply_session(row(
        "c1",
        Some("p1"),
        None,
        None,
        Some(stamp("2026-11-22T23:58:00.000Z")),
        None,
    ));
    assert_eq!(
        store.forget_inactive(
            stamp("2026-11-23T00:00:00.000Z"),
            stamp("2026-11-23T00:01:00.000Z")
        ),
        0
    );
    assert!(store.sessions().any(|session| session.id() == "p1"));
}

fn week_of_subagents(store: &mut OpenCodeStore, monday: DateTime<Utc>, week: i64, per_week: i64) {
    for s in 0..per_week {
        let id = format!("ses_w{week:03}_parent_{s:05}_0123456789");
        let busy = monday + chrono::TimeDelta::minutes(s);
        store.apply_session(row(
            &id,
            None,
            None,
            None,
            Some(busy),
            Some(busy + chrono::TimeDelta::seconds(30)),
        ));
        let child = format!("ses_w{week:03}_child__{s:05}_0123456789");
        store.apply_session(row(
            &child,
            Some(&id),
            None,
            None,
            Some(busy),
            Some(busy + chrono::TimeDelta::seconds(20)),
        ));
        store.apply_answer(answer(
            &child,
            &format!("{child}-a"),
            "gateway/m",
            usage(1, 1),
            0.01,
        ));
    }
}

#[test]
fn the_known_map_is_empty_after_fifty_two_weeks_of_forgotten_subagents() {
    let mut store = OpenCodeStore::default();
    let start = stamp("2026-01-05T00:00:00.000Z");
    let mut after_forget = Vec::new();
    for week in 0..52_i64 {
        let monday = start + chrono::TimeDelta::weeks(week);
        week_of_subagents(&mut store, monday, week, 40);
        let next_monday = monday + chrono::TimeDelta::days(7);
        store.forget_inactive(next_monday, next_monday);
        after_forget.push((store.sessions().count(), store.known.len()));
    }
    eprintln!(
        "k5c: after forget, (sessions, known) at weeks 1, 26, 52: {:?} {:?} {:?}",
        after_forget[0], after_forget[25], after_forget[51]
    );
    assert_eq!(
        after_forget[51],
        (0, 0),
        "every session is forgotten, yet the known map keeps one entry per subagent ever seen"
    );
}
