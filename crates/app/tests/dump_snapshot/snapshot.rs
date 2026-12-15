use super::*;

const EMPTY_OUTPUT: &str = concat!(
    "collapsed idle today=$0.00\n",
    "ring -\n",
    "tps - window=60s combined=-\n",
    "today $0.00\n",
    "week $0.00\n",
    "month $0.00\n",
    "models -\n",
    "agents -\n",
    "model_tokens -\n",
    "agent_tokens -\n",
    "unpriced -\n",
    "seen -\n",
);

fn missing_logs(root: &Path) -> PathBuf {
    root.join("nope")
}

#[test]
fn default_settings() {
    let fixture = Fixture::new("default");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");

    let (stdout, stderr, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(stdout, DEFAULT_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("cold scan: 6 files, "), "{stderr}");
    assert!(!settings.exists(), "settings file must not be created");
}

#[test]
fn empty_filters_show_scratch_folder() {
    let fixture = Fixture::new("empty-filters");
    fixture.write_all_logs();
    let settings = fixture.write("settings.toml", "session_filters = []\n");

    let (stdout, _, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=2 total=$8.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row claude running since=2026-11-25T06:11:00Z last=2026-11-25T06:11:30Z cost=$4.00 model=opus name=x\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$1.00 model=sonnet name=beta\n",
            "ring -\n",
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
fn price_overrides_apply() {
    let fixture = Fixture::new("overrides");
    fixture.write_all_logs();
    let settings = fixture.write(
        "settings.toml",
        "[prices.claude-sonnet-5-5]\noutput = 20.0\n\n[prices.\"qwen3.8-flash-next\"]\noutput = 0.0\n",
    );

    let (stdout, _, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(code, Some(0));
    assert_eq!(
        stdout,
        concat!(
            "collapsed running claude count=1 total=$4.50\n",
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=Alpha\n",
            "row claude idle since=- last=2026-11-25T06:01:00Z cost=$2.00 model=sonnet name=beta\n",
            "ring -\n",
            "tps - window=60s combined=-\n",
            "today $10.50\n",
            "week $12.50\n",
            "month $14.50\n",
            "models opus=$10.00,sonnet=$2.00,haiku=$0.50\n",
            "agents Claude=$12.50\n",
            "model_tokens opus=2.1M,haiku=1.0M,sonnet=100k,qwen3.8-flash-next=10\n",
            "agent_tokens Claude=3.2M\n",
            "unpriced -\n",
            "seen claude-haiku-5-5,claude-opus-5-5,claude-sonnet-5-5,qwen3.8-flash-next\n",
        )
    );
}

#[test]
fn invalid_settings_fall_back_to_defaults() {
    let fixture = Fixture::new("invalid-settings");
    fixture.write_all_logs();
    let settings = fixture.write("settings.toml", "session_filters = 5\n");

    let (stdout, stderr, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(stdout, DEFAULT_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("using defaults"), "{stderr}");
    assert!(
        stderr.contains(&settings.display().to_string()),
        "stderr must name the settings path: {stderr}"
    );
}

#[test]
fn missing_logs_folder() {
    let fixture = Fixture::new("missing-logs");
    fixture.write_all_logs();
    let settings = fixture.root.join("none.toml");

    let (stdout, stderr, code) = fixture.dump(&missing_logs(&fixture.root), &settings);

    assert_eq!(stdout, EMPTY_OUTPUT);
    assert_eq!(code, Some(0));
    assert!(stderr.contains("cold scan: 0 files"), "{stderr}");
}

#[test]
fn unknown_flag_fails() {
    let fixture = Fixture::new("unknown-flag");
    let output = Command::new(env!("CARGO_BIN_EXE_magic-island"))
        .args(["--dump-snapshot", "--bogus", "--log-file"])
        .arg(fixture.log_file())
        .output()
        .expect("the binary runs");
    assert!(
        !output.status.success(),
        "an unknown flag must exit non-zero"
    );
}

#[test]
fn log_file_flag_moves_the_started_line() {
    let fixture = Fixture::new("log-file");
    let settings = fixture.root.join("none.toml");

    let (_, stderr, code) = fixture.dump(&default_logs(&fixture.root), &settings);

    assert_eq!(code, Some(0), "{stderr}");
    let log = fs::read_to_string(fixture.log_file()).expect("the flag names the log file");
    let started = format!("magic-island {} started", env!("CARGO_PKG_VERSION"));
    assert!(log.contains(&started), "{log}");
}

#[test]
fn the_dump_backfills_a_missing_day_and_shows_the_month() {
    let fixture = Fixture::new("month-backfill");
    let today = chrono::Local::now().date_naive();
    let then = today
        .checked_sub_signed(chrono::TimeDelta::days(10))
        .expect("the test date is inside the chrono range");
    let day = then.format("%Y-%m-%d").to_string();
    let log = format!(
        concat!(
            "{{\"type\":\"user\",\"timestamp\":\"{day}T10:00:00.000Z\",\"cwd\":\"J:\\\\proj\\\\old\",\"message\":{{\"role\":\"user\",\"content\":\"Old\"}}}}\n",
            "{{\"type\":\"assistant\",\"timestamp\":\"{day}T10:01:00.000Z\",\"requestId\":\"req_o1\",\"message\":{{\"id\":\"msg_o1\",\"model\":\"claude-opus-5-5\",\"stop_reason\":\"end_turn\",\"usage\":{{\"input_tokens\":1000000,\"output_tokens\":0}}}}}}\n"
        ),
        day = day
    );
    let old = fixture.write("J--proj-old/oooo9999.jsonl", &log);
    fixture.set_mtime(&old, &format!("{day}T10:01:00Z"));
    let settings = fixture.write("settings.toml", "session_filters = [\"**/*.jsonl\"]\n");

    let now = format!("{}T21:00:00Z", today.format("%Y-%m-%d"));
    let now_utc = chrono::DateTime::parse_from_rfc3339(&now)
        .expect("valid timestamp")
        .with_timezone(&chrono::Utc);
    let ledger_path = fixture.root.join("ledger\\days.json");
    fs::create_dir_all(ledger_path.parent().unwrap()).unwrap();
    fs::write(&ledger_path, preseeded_ledger_json(now_utc, then)).unwrap();

    let (stdout, _stderr, code) = fixture.dump_with(
        &default_logs(&fixture.root),
        &settings,
        &[
            "--no-limits",
            "--now",
            &now,
            "--ledger",
            ledger_path.to_str().unwrap(),
        ],
    );

    assert_eq!(code, Some(0), "{_stderr}");
    assert!(stdout.contains("week $0.00\n"), "{stdout}");
    assert!(stdout.contains("month $4.00\n"), "{stdout}");

    let written = fs::read_to_string(&ledger_path).expect("the dump persists the ledger");
    let reloaded = magic_island_ledger::Ledger::from_json(&written).expect("it parses");
    assert!(reloaded.contains_day(then, &chrono::Local));
}

fn preseeded_ledger_json(now: chrono::DateTime<chrono::Utc>, skip: chrono::NaiveDate) -> String {
    use magic_island_domain::period::day_bounds;
    use magic_island_ledger::{Ledger, LedgerDay};
    use magic_island_pricing::PriceTable;

    let prices = PriceTable::embedded();
    let mut ledger = Ledger::new(prices.tiers(), vec!["**/*.jsonl".to_string()]);
    let floor_day = magic_island_domain::period::memory_floor(now, &chrono::Local)
        .with_timezone(&chrono::Local)
        .date_naive();
    let mut date = now
        .with_timezone(&chrono::Local)
        .date_naive()
        .checked_sub_signed(chrono::TimeDelta::days(29))
        .expect("the test window is inside the chrono range");
    while date < floor_day {
        if date != skip {
            let (start, end) = day_bounds(date, &chrono::Local);
            ledger.insert(date, LedgerDay::empty(start, end));
        }
        date = date
            .checked_add_signed(chrono::TimeDelta::days(1))
            .expect("the test window is inside the chrono range");
    }
    ledger.to_json()
}
