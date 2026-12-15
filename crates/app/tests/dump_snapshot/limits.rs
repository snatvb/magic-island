use super::*;

#[test]
fn fake_limits_show_bars_and_ring() {
    let fixture = Fixture::new("fake-limits");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");
    let usage = fixture.write(
        "usage.json",
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"u1","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":60,"resets_at":"2026-11-25T08:50:00+00:00"},"seven_day":{"utilization":20,"resets_at":"2026-11-28T06:20:00+00:00"},"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":[{"display_name":"Fable","utilization":0,"resets_at":"2026-11-28T06:20:00+00:00"}]}}}}"#,
    );
    let usage_path = usage.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=1 total=$4.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
            "bar five-hour remaining=40.0 time_left=50.0 pace=ahead resets=2026-11-25T08:50:00Z\n",
            "bar seven-day remaining=80.0 time_left=42.9 pace=under resets=2026-11-28T06:20:00Z\n",
            "ring outer=five-hour used=60.0 inner=seven-day used=20.0\n",
            "tps - window=60s combined=-\n",
            "today $9.50\n",
            "week $11.50\n",
            "month $13.50\n",
            "models opus=$10.00,sonnet=$1.00,haiku=$0.50\n",
            "agents Claude=$11.50\n",
            "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M\n",
            "unpriced qwen3.8-flash-next\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}

#[test]
fn fake_limits_off_mode_prints_no_ring_line() {
    let fixture = Fixture::new("fake-limits-off");
    fixture.write_all_logs();
    let settings = fixture.write("ring_off.toml", "limit_ring = \"off\"\n");
    let usage = fixture.write(
        "usage.json",
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"u1","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":60,"resets_at":"2026-11-25T08:50:00+00:00"},"seven_day":{"utilization":20,"resets_at":"2026-11-28T06:20:00+00:00"},"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":[]}}}}"#,
    );
    let usage_path = usage.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(code, Some(0));
    assert!(stdout.contains("ring -\n"), "{stdout}");
    assert!(!stdout.contains("outer="), "{stdout}");
}

#[test]
fn fake_limits_single_mode_prints_only_its_own_line() {
    let fixture = Fixture::new("fake-limits-five-hour");
    fixture.write_all_logs();
    let settings = fixture.write("ring_five.toml", "limit_ring = \"five_hour\"\n");
    let usage = fixture.write(
        "usage.json",
        r#"{"type":"control_response","response":{"subtype":"success","request_id":"u1","response":{"rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":60,"resets_at":"2026-11-25T08:50:00+00:00"},"seven_day":{"utilization":20,"resets_at":"2026-11-28T06:20:00+00:00"},"seven_day_opus":null,"seven_day_sonnet":null,"model_scoped":[]}}}}"#,
    );
    let usage_path = usage.display().to_string();

    let (stdout, _, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(code, Some(0));
    assert!(stdout.contains("ring five-hour used=60.0\n"), "{stdout}");
    assert!(!stdout.contains("seven-day used"), "{stdout}");
    assert!(!stdout.contains("outer="), "{stdout}");
}

#[test]
fn fake_limits_bad_file_shows_no_limits() {
    let fixture = Fixture::new("fake-limits-bad");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");
    let usage = fixture.write("usage.json", "not json");
    let usage_path = usage.display().to_string();

    let (stdout, stderr, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &["--fake-limits", &usage_path],
    );

    assert_eq!(stdout, DEFAULT_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("limits: "), "{stderr}");
}

#[test]
fn no_limits_and_fake_limits_together_fail() {
    let fixture = Fixture::new("conflicting-limits");
    let output = Command::new(env!("CARGO_BIN_EXE_magic-island"))
        .args([
            "--dump-snapshot",
            "--no-limits",
            "--fake-limits",
            "D:\\u.json",
            "--log-file",
        ])
        .arg(fixture.log_file())
        .output()
        .expect("the binary runs");
    assert!(
        !output.status.success(),
        "conflicting flags must exit non-zero"
    );
}
