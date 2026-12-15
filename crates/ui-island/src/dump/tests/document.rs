use super::*;

#[test]
fn an_empty_snapshot_renders_the_idle_skeleton() {
    assert_eq!(
        dump(&empty_snapshot()),
        "collapsed idle today=$0.00\nring -\ntps - window=60s combined=-\ntoday $0.00\nweek $0.00\nmonth —\nmodels -\nagents -\nmodel_tokens -\nagent_tokens -\nunpriced -\nseen -\n"
    );
}

#[test]
fn the_tps_line_sits_between_the_ring_and_the_today_lines() {
    let mut snapshot = empty_snapshot();
    snapshot.live_tokens_per_second = Some(240.5);
    assert!(
        dump(&snapshot).contains("ring -\ntps 240.5 window=60s combined=-\ntoday $0.00\n"),
        "{}",
        dump(&snapshot)
    );
    snapshot.live_tokens_per_second = None;
    assert!(
        dump(&snapshot).contains("ring -\ntps - window=60s combined=-\ntoday $0.00\n"),
        "{}",
        dump(&snapshot)
    );
}

#[test]
fn the_tps_line_names_the_window_the_speed_was_measured_over() {
    let mut snapshot = empty_snapshot();
    snapshot.live_tokens_per_second = Some(10.0);
    for (word, window) in [
        ("15s", SpeedWindow::S15),
        ("30s", SpeedWindow::S30),
        ("60s", SpeedWindow::M1),
        ("2m", SpeedWindow::M2),
        ("5m", SpeedWindow::M5),
    ] {
        assert!(
            dump_with_window(&snapshot, window)
                .contains(&format!("tps 10.0 window={word} combined=-\n")),
            "{word}: {}",
            dump_with_window(&snapshot, window)
        );
    }
}

#[test]
fn the_tps_line_carries_the_combined_sum_and_a_dash_when_there_is_none() {
    let mut snapshot = empty_snapshot();
    snapshot.live_tokens_per_second = Some(20.0);
    snapshot.combined = Some(30.5);
    let text = dump(&snapshot);
    assert!(
        text.contains("tps 20.0 window=60s combined=30.5\n"),
        "{text}"
    );
    snapshot.combined = None;
    let text = dump(&snapshot);
    assert!(text.contains("tps 20.0 window=60s combined=-\n"), "{text}");
}

#[test]
fn the_full_text_keeps_the_documented_line_order() {
    let mut snapshot = base(vec![row(
        Some("2026-11-25T06:05:00Z"),
        Some("2026-11-25T06:12:00Z"),
        4.50,
        "opus",
        "My thread",
    )]);
    snapshot.collapsed = Collapsed::Running {
        providers: vec![Provider::Claude],
        total_usd: 4.50,
        count: 1,
    };
    let five_hour = bar(
        LimitKind::FiveHour,
        40.0,
        60.0,
        PaceVerdict::Under,
        "2026-11-25T10:00:00Z",
    );
    snapshot.limit_groups = vec![LimitGroup::new(Provider::Claude, vec![five_hour])];
    snapshot.rings.fuller = Some(LimitRing {
        kind: LimitKind::FiveHour,
        used_percent: 60.0,
        time_left_percent: 100.0,
    });
    snapshot.today_usd = 4.50;
    snapshot.week_usd = 6.50;
    snapshot.unpriced_models = BTreeSet::from(["qwen".to_string()]);
    snapshot.models_seen = BTreeSet::from(["claude-opus-5-5".to_string()]);
    assert_eq!(
        dump_as(&snapshot, LimitRingMode::Fuller, OuterRing::FiveHour),
        concat!(
            "collapsed running claude count=1 total=$4.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=My thread\n",
            "bar five-hour remaining=40.0 time_left=60.0 pace=under resets=2026-11-25T10:00:00Z\n",
            "ring five-hour used=60.0\n",
            "tps - window=60s combined=-\n",
            "today $4.50\n",
            "week $6.50\n",
            "month —\n",
            "models -\n",
            "agents -\n",
            "model_tokens -\n",
            "agent_tokens -\n",
            "unpriced qwen\n",
            "seen claude-opus-5-5\n",
        )
    );
}
