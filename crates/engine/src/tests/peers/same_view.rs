use super::*;

fn five_hour_limit() -> LimitWindow {
    LimitWindow {
        kind: LimitKind::FiveHour,
        used_percent: 30.0,
        window_minutes: 300,
        resets_at: Some(utc("2026-12-04T13:00:00Z")),
    }
}

fn limits_arrive() -> DataEvent {
    DataEvent::Limits {
        provider: Provider::Claude,
        windows: vec![five_hour_limit()],
        problem: None,
    }
}

#[test]
fn a_rebuild_counts_a_second_snapshot_only_for_another_view() {
    let own = on_period(Period::Today);
    let cases = [
        ("nobody", vec![], 0),
        ("same", vec![Period::Today], 0),
        ("two same", vec![Period::Today, Period::Today], 0),
        ("other", vec![Period::Days7], 1),
        ("both", vec![Period::Today, Period::Days7], 1),
    ];
    let reads_with = |periods: &[Period]| {
        let served = Served::started(finished_logs("peers-reads"), &own);
        served.batch(
            periods
                .iter()
                .enumerate()
                .map(|(index, period)| joins(&format!("peer{index}"), &on_period(*period))),
        );
        let before = served.clock_reads.load(Ordering::SeqCst);
        served.batch([DataEvent::ViewChanged]);
        let reads = served.clock_reads.load(Ordering::SeqCst) - before;
        served.stop();
        reads
    };
    let alone = reads_with(&[]);
    for (name, periods, extra) in cases {
        let reads_of_the_day = usize::from(!periods.is_empty());
        let reads = reads_with(&periods) - alone;
        assert_eq!(reads, reads_of_the_day + extra, "{name}");
    }
}

#[test]
fn a_peer_gets_the_snapshot_of_its_view_without_the_limits() {
    let own = on_period(Period::Today);
    for period in [Period::Today, Period::Days7] {
        let served = Served::started(finished_logs("peers-same"), &own);
        let view = on_period(period);

        let heard = served.batch([limits_arrive(), joins("mac", &view)]);

        let (_, clock) = movable_clock(utc(NOON));
        let mut source = scanned_source(&served.root, own.switches(), clock);
        source.set_limits(Provider::Claude, vec![five_hour_limit()], None);
        let counted = source.snapshot_for(&source.peer_view(&view));
        assert!(!counted.limit_groups.is_empty());
        assert_ne!(counted.rings, LimitRings::default());
        let expected = IslandSnapshot {
            limit_groups: Vec::new(),
            rings: LimitRings::default(),
            ..counted
        };
        assert_eq!(*state_of(&heard, "mac"), expected, "{period:?}");
        served.stop();
    }
}

#[test]
fn limits_that_only_grow_older_send_no_state() {
    for period in [Period::Today, Period::Days7] {
        let served = Served::started(finished_logs("peers-limits"), &on_period(Period::Today));
        served.batch([limits_arrive(), joins("mac", &on_period(period))]);

        served.move_clock("2026-12-04T12:10:00Z");
        let heard = served.pass(IDLE);

        assert_eq!(trace(&heard), ["own"], "{period:?}");
        served.stop();
    }
}

#[test]
fn a_peer_keeps_its_numbers_when_the_own_view_moves_away_from_its_view() {
    let today = on_period(Period::Today);
    let served = Served::started(finished_logs("peers-apart"), &today);
    served.batch([joins("mac", &today)]);

    served.own.choices().set(&PERIOD, Period::Days7);
    let before_the_event = served.pass(IDLE);
    let after_the_event = served.batch([DataEvent::ViewChanged]);
    let answered = served.batch([served.append_claude_answer("msg_new")]);

    assert_eq!(trace(&before_the_event), ["own"]);
    assert_eq!(trace(&after_the_event), ["own view"]);
    assert_eq!(trace(&answered), ["own", "mac"]);
    let snapshot = state_of(&answered, "mac");
    assert_eq!(snapshot.period, Period::Today);
    assert_eq!(snapshot.rows.len(), 1);
    served.stop();
}
