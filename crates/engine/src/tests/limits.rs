use super::*;

use magic_island_settings::{LIMITS_FROM, LimitsFrom};

type Row = (&'static [(Provider, Option<f64>)], Option<f64>);

fn five_hour_used(used_percent: f64) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::FiveHour,
        used_percent,
        window_minutes: 300,
        resets_at: Some(utc("2026-11-25T11:00:00Z")),
    }
}

fn ring_used(snapshot: &IslandSnapshot) -> Option<f64> {
    snapshot.rings.fuller.as_ref().map(|ring| ring.used_percent)
}

#[test]
fn the_snapshot_shows_the_most_spent_provider() {
    let root = TempRoot::new("limits-most-spent");
    let rows: [Row; 4] = [
        (&[(Provider::Claude, Some(60.0))], Some(60.0)),
        (
            &[
                (Provider::Claude, Some(60.0)),
                (Provider::OpenCode, Some(80.0)),
            ],
            Some(80.0),
        ),
        (
            &[(Provider::Claude, Some(60.0)), (Provider::OpenCode, None)],
            Some(60.0),
        ),
        (&[(Provider::Claude, None)], None),
    ];
    for (limits, expected) in rows {
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let mut source = root.source(clock);
        for (provider, used) in limits {
            source.set_limits(
                *provider,
                used.map(five_hour_used).into_iter().collect(),
                None,
            );
        }

        let snapshot = source.snapshot();

        assert_eq!(
            snapshot.rings.fuller.as_ref().map(|ring| ring.used_percent),
            expected
        );
        assert_eq!(snapshot.limit_groups.is_empty(), expected.is_none());
    }
}

#[test]
fn the_limits_setting_picks_the_shown_provider() {
    type Pick = (&'static [(Provider, f64)], LimitsFrom, f64);
    let root = TempRoot::new("limits-setting");
    let both: &[(Provider, f64)] = &[(Provider::Claude, 30.0), (Provider::Codex, 70.0)];
    let rows: [Pick; 4] = [
        (both, LimitsFrom::MostSpent, 70.0),
        (both, LimitsFrom::Agent(Provider::Claude), 30.0),
        (both, LimitsFrom::Agent(Provider::Codex), 70.0),
        (
            &[(Provider::Codex, 70.0)],
            LimitsFrom::Agent(Provider::Claude),
            70.0,
        ),
    ];
    for (limits, choice, expected) in rows {
        let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
        let speed = SpeedWindowSwitches::default();
        speed.choices().set(&LIMITS_FROM, choice);
        let mut source = root.source(clock).with_speed_switches(speed);
        for (provider, used) in limits {
            source.set_limits(*provider, vec![five_hour_used(*used)], None);
        }

        let snapshot = source.snapshot();

        assert_eq!(ring_used(&snapshot), Some(expected), "{choice:?}");
    }
}

#[test]
fn set_limits_shows_a_ring_and_a_bar() {
    let root = TempRoot::new("limits-set");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let mut source = root.source(clock);
    source.set_limits(
        Provider::Claude,
        vec![LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            window_minutes: 300,
            resets_at: Some(utc("2026-11-25T11:00:00Z")),
        }],
        None,
    );

    let snapshot = source.snapshot();
    assert_eq!(snapshot.limit_groups[0].bars.len(), 1);
    assert_eq!(snapshot.limit_groups[0].bars[0].kind, LimitKind::FiveHour);
    let five_hour = snapshot.rings.five_hour.as_ref().expect("five hour ring");
    assert_eq!(five_hour.kind, LimitKind::FiveHour);
    assert_eq!(five_hour.used_percent, 60.0);
    assert!(
        (five_hour.time_left_percent - 20.0).abs() < 1e-6,
        "{:?}",
        five_hour.time_left_percent
    );
    let fuller = snapshot.rings.fuller.as_ref().expect("fuller ring");
    assert_eq!(fuller.kind, LimitKind::FiveHour);
    assert_eq!(fuller.used_percent, 60.0);
    assert!(
        (fuller.time_left_percent - 20.0).abs() < 1e-6,
        "{:?}",
        fuller.time_left_percent
    );
}

#[test]
fn replacing_limits_with_an_empty_list_empties_the_snapshot() {
    let root = TempRoot::new("limits-empty");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let mut source = root.source(clock);
    source.set_limits(
        Provider::Claude,
        vec![LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent: 60.0,
            window_minutes: 300,
            resets_at: Some(utc("2026-11-25T11:00:00Z")),
        }],
        None,
    );
    source.set_limits(Provider::Claude, Vec::new(), None);

    let snapshot = source.snapshot();
    assert!(snapshot.limit_groups.is_empty());
    assert_eq!(snapshot.rings, LimitRings::default());
}

#[test]
fn a_limits_event_delivers_a_ring() {
    let root = TempRoot::new("loop-limits");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let (events, snapshots, handle, time) =
        spawn_loop(root.source(clock), loop_timings(50, 10_000));
    let initial = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(initial.rings, LimitRings::default());

    events
        .send(DataEvent::Limits {
            provider: Provider::Claude,
            windows: vec![five_hour_used(60.0)],
            problem: None,
        })
        .unwrap();
    time.run_for(Duration::from_millis(50));

    let updated = next_snapshot(&snapshots, Duration::from_secs(2));
    let fuller = updated.rings.fuller.as_ref().expect("fuller ring");
    assert_eq!(fuller.kind, LimitKind::FiveHour);
    assert_eq!(fuller.used_percent, 60.0);
    assert!(
        (fuller.time_left_percent - 20.0).abs() < 1e-6,
        "{:?}",
        fuller.time_left_percent
    );
    assert_eq!(updated.rings.week, None);
    assert_eq!(updated.limit_groups[0].bars.len(), 1);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_limits_event_with_a_problem_reaches_the_snapshot_group() {
    let root = TempRoot::new("loop-limits-problem");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let (events, snapshots, handle, time) =
        spawn_loop(root.source(clock), loop_timings(50, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    events
        .send(DataEvent::Limits {
            provider: Provider::Claude,
            windows: Vec::new(),
            problem: Some("claude not found".to_string()),
        })
        .unwrap();
    time.run_for(Duration::from_millis(50));

    let updated = next_snapshot(&snapshots, Duration::from_secs(2));
    assert_eq!(updated.limit_groups.len(), 1);
    assert_eq!(updated.limit_groups[0].provider, Provider::Claude);
    assert!(updated.limit_groups[0].bars.is_empty());
    assert_eq!(
        updated.limit_groups[0].problem.as_deref(),
        Some("claude not found")
    );
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn two_limits_events_in_one_window_keep_only_the_last() {
    let root = TempRoot::new("loop-limits-batch");
    let (_, clock) = movable_clock(utc("2026-11-25T10:00:00Z"));
    let (events, snapshots, handle, time) =
        spawn_loop(root.source(clock), loop_timings(600, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    events
        .send(DataEvent::Limits {
            provider: Provider::Claude,
            windows: vec![five_hour_used(60.0)],
            problem: None,
        })
        .unwrap();
    events
        .send(DataEvent::Limits {
            provider: Provider::Claude,
            windows: vec![five_hour_used(70.0)],
            problem: None,
        })
        .unwrap();
    time.run_for(Duration::from_millis(600));

    let batched = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(ring_used(&batched).unwrap_or_default(), 70.0));
    time.run_for(Duration::from_millis(500));
    expect_no_snapshot(&snapshots, &time);
    drop(events);
    handle.join().expect("the loop thread ends");
}

#[test]
fn a_file_event_and_a_limits_event_in_one_window_share_one_snapshot() {
    let root = TempRoot::new("loop-limits-with-file");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, loop_timings(600, 10_000));
    next_snapshot(&snapshots, Duration::from_secs(2));

    let file = root.path.join("p/s1.jsonl");
    append_line(
        &file,
        &opus_line("2026-11-25T10:02:00.000Z", "msg_a", "end_turn"),
    );
    events.send(changed(vec![file])).unwrap();
    events
        .send(DataEvent::Limits {
            provider: Provider::Claude,
            windows: vec![five_hour_used(60.0)],
            problem: None,
        })
        .unwrap();
    time.run_for(Duration::from_millis(600));

    let batched = next_snapshot(&snapshots, Duration::from_secs(2));
    assert!(within(batched.today_usd, 4.0), "{:?}", batched.today_usd);
    assert!(within(ring_used(&batched).unwrap_or_default(), 60.0));
    time.run_for(Duration::from_millis(500));
    expect_no_snapshot(&snapshots, &time);
    drop(events);
    handle.join().expect("the loop thread ends");
}
