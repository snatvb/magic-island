use std::collections::BTreeSet;

use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};

use magic_island_domain::limits::LimitKind;
use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{
    Collapsed, IslandSnapshot, LimitGroup, LimitRing, LimitRings, LimitShare, SessionRow, Share,
};

use super::MachineState;

const NOW_MILLIS: i64 = 1_790_000_000_123;

fn at(millis: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(millis).unwrap()
}

fn words(words: &[&str]) -> BTreeSet<String> {
    words.iter().map(|word| word.to_string()).collect()
}

fn share(label: &str, usd: f64, tokens: u64) -> Share {
    share_of(Provider::Claude, label, usd, tokens)
}

fn share_of(provider: Provider, label: &str, usd: f64, tokens: u64) -> Share {
    Share {
        label: label.to_string(),
        provider,
        usd,
        tokens,
    }
}

fn idle_snapshot() -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Idle { usd: None },
        live_tokens_per_second: None,
        combined: None,
        period: Period::Today,
        rows: Vec::new(),
        limit_groups: Vec::new(),
        rings: LimitRings::default(),
        today_usd: 0.0,
        week_usd: 0.0,
        month_usd: None,
        today_models: Vec::new(),
        today_agents: Vec::new(),
        week_models: Vec::new(),
        week_agents: Vec::new(),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models: BTreeSet::new(),
        models_seen: BTreeSet::new(),
        reported_models: BTreeSet::new(),
    }
}

fn full_row() -> SessionRow {
    SessionRow {
        id: "root".to_string(),
        provider: Provider::Claude,
        name: "Fix \"quotes\"\nand lines".to_string(),
        model: "Opus".to_string(),
        cost_usd: 12.5,
        tokens: u64::MAX,
        tokens_per_second: Some(41.25),
        running_since: Some(at(NOW_MILLIS - 90_000)),
        last_activity: Some(at(NOW_MILLIS)),
        limit_share: LimitShare {
            week: Some(3.5),
            five_hour: Some(17.25),
        },
        children: vec![
            SessionRow {
                tokens: 7,
                ..SessionRow::new(Provider::Codex, "first-child")
            },
            SessionRow::new(Provider::OpenCode, "second-child"),
        ],
    }
}

fn full_snapshot() -> IslandSnapshot {
    IslandSnapshot {
        collapsed: Collapsed::Running {
            providers: vec![Provider::Claude, Provider::OpenCode, Provider::Codex],
            total_usd: 12.75,
            count: 3,
        },
        live_tokens_per_second: Some(80.5),
        combined: Some(95.75),
        period: Period::Days7,
        rows: vec![
            full_row(),
            SessionRow::new(Provider::Antigravity, "finished"),
        ],
        limit_groups: Vec::new(),
        rings: LimitRings::default(),
        today_usd: 1.5,
        week_usd: 2.5,
        month_usd: Some(3.5),
        today_models: vec![share("today model", 1.0, 1)],
        today_agents: vec![share("today agent", 2.0, 2)],
        week_models: vec![share("week model", 3.0, 3)],
        week_agents: vec![share("week agent", 4.0, 4)],
        month_models: vec![share("month model", 5.0, 5)],
        month_agents: vec![share("month agent", 6.0, 6)],
        unpriced_models: words(&["unpriced"]),
        models_seen: words(&["seen", "seen too"]),
        reported_models: words(&["reported"]),
    }
}

fn to_text(snapshot: &IslandSnapshot) -> String {
    serde_json::to_string(&MachineState::of(snapshot)).unwrap()
}

fn read(text: &str) -> serde_json::Result<IslandSnapshot> {
    serde_json::from_str::<MachineState>(text).map(MachineState::into_snapshot)
}

fn minimal_state() -> Value {
    json!({
        "collapsed": {"idle": {}},
        "period": "today",
        "today_usd": 0.0,
        "week_usd": 0.0,
    })
}

fn row_state(provider: &str, id: &str) -> Value {
    json!({
        "id": id,
        "provider": provider,
        "name": id,
        "model": "",
        "usd": 0.0,
        "tokens": 0,
    })
}

fn with_field(mut object: Value, field: &str, value: Value) -> Value {
    object[field] = value;
    object
}

fn without_field(mut object: Value, field: &str) -> Value {
    object.as_object_mut().unwrap().remove(field).unwrap();
    object
}

fn state_with_row(row: Value) -> Value {
    with_field(minimal_state(), "rows", json!([row]))
}

fn nested_rows(depth: usize) -> Value {
    let mut row = row_state("claude", "deepest");
    for _ in 1..depth {
        row = with_field(row_state("claude", "outer"), "children", json!([row]));
    }
    row
}

#[test]
fn every_field_crosses_unchanged() {
    let snapshot = full_snapshot();
    assert_eq!(read(&to_text(&snapshot)).unwrap(), snapshot);
}

#[test]
fn rings_and_limit_groups_stay_on_their_machine() {
    let mut snapshot = full_snapshot();
    snapshot.limit_groups = vec![LimitGroup::new(Provider::Claude, Vec::new())];
    snapshot.rings.week = Some(LimitRing {
        kind: LimitKind::SevenDay,
        used_percent: 40.0,
        time_left_percent: 60.0,
    });
    assert_eq!(to_text(&snapshot), to_text(&full_snapshot()));
    assert_eq!(read(&to_text(&snapshot)).unwrap(), full_snapshot());
}

#[test]
fn empty_values_are_left_out_of_the_json() {
    let mut idle = idle_snapshot();
    assert_eq!(
        serde_json::to_value(MachineState::of(&idle)).unwrap(),
        minimal_state()
    );
    assert_eq!(read(&to_text(&idle)).unwrap(), idle);

    idle.rows = vec![SessionRow::new(Provider::Claude, "quiet")];
    assert_eq!(
        serde_json::to_value(MachineState::of(&idle)).unwrap(),
        state_with_row(row_state("claude", "quiet"))
    );
    assert_eq!(read(&to_text(&idle)).unwrap(), idle);
}

#[test]
fn json_words_are_the_agreed_ones() {
    assert_eq!(
        serde_json::to_value(MachineState::of(&full_snapshot())).unwrap(),
        json!({
            "collapsed": {"running": {
                "providers": ["claude", "opencode", "codex"],
                "usd": 12.75,
                "count": 3,
            }},
            "live_speed": 80.5,
            "combined_speed": 95.75,
            "period": "7d",
            "rows": [
                {
                    "id": "root",
                    "provider": "claude",
                    "name": "Fix \"quotes\"\nand lines",
                    "model": "Opus",
                    "usd": 12.5,
                    "tokens": u64::MAX,
                    "speed": 41.25,
                    "running_since": 1_789_999_910_123_i64,
                    "last_activity": 1_790_000_000_123_i64,
                    "week_limit_share": 3.5,
                    "five_hour_limit_share": 17.25,
                    "children": [
                        with_field(row_state("codex", "first-child"), "tokens", json!(7)),
                        row_state("opencode", "second-child"),
                    ],
                },
                row_state("antigravity", "finished"),
            ],
            "today_usd": 1.5,
            "week_usd": 2.5,
            "month_usd": 3.5,
            "today_models": [{"label": "today model", "provider": "claude", "usd": 1.0, "tokens": 1}],
            "today_agents": [{"label": "today agent", "provider": "claude", "usd": 2.0, "tokens": 2}],
            "week_models": [{"label": "week model", "provider": "claude", "usd": 3.0, "tokens": 3}],
            "week_agents": [{"label": "week agent", "provider": "claude", "usd": 4.0, "tokens": 4}],
            "month_models": [{"label": "month model", "provider": "claude", "usd": 5.0, "tokens": 5}],
            "month_agents": [{"label": "month agent", "provider": "claude", "usd": 6.0, "tokens": 6}],
            "unpriced_models": ["unpriced"],
            "models_seen": ["seen", "seen too"],
            "reported_models": ["reported"],
        })
    );
}

#[test]
fn every_period_travels_as_its_settings_word() {
    for (period, word) in [
        (Period::Today, "today"),
        (Period::Hours24, "24h"),
        (Period::Days7, "7d"),
        (Period::Days30, "30d"),
    ] {
        let snapshot = IslandSnapshot {
            period,
            ..idle_snapshot()
        };
        let state = with_field(minimal_state(), "period", json!(word));
        assert_eq!(
            serde_json::to_value(MachineState::of(&snapshot)).unwrap(),
            state
        );
        assert_eq!(read(&state.to_string()).unwrap(), snapshot);
    }
}

#[test]
fn instants_keep_whole_milliseconds() {
    for (sent, received) in [
        (at(NOW_MILLIS), at(NOW_MILLIS)),
        (
            at(NOW_MILLIS) + TimeDelta::microseconds(456),
            at(NOW_MILLIS),
        ),
        (at(-1_500) + TimeDelta::microseconds(456), at(-1_500)),
    ] {
        let mut snapshot = idle_snapshot();
        snapshot.rows = vec![SessionRow {
            running_since: Some(sent),
            last_activity: Some(sent),
            ..SessionRow::new(Provider::Claude, "row")
        }];
        let state = MachineState::of(&snapshot);
        let text = serde_json::to_string(&state).unwrap();
        assert_eq!(serde_json::from_str::<MachineState>(&text).unwrap(), state);
        let row = &read(&text).unwrap().rows[0];
        assert_eq!(
            (row.running_since, row.last_activity),
            (Some(received), Some(received)),
            "{sent}"
        );
    }
}

#[test]
fn rows_of_unknown_providers_are_dropped() {
    let known = |id: &str| SessionRow::new(Provider::Claude, id);
    let parent = |provider: &str, children: Value| {
        with_field(row_state(provider, "parent"), "children", children)
    };
    for (rows, expected) in [
        (
            json!([
                row_state("claude", "first"),
                row_state("future-agent", "unknown"),
                row_state("claude", "last"),
            ]),
            vec![known("first"), known("last")],
        ),
        (
            json!([parent(
                "future-agent",
                json!([row_state("claude", "child")])
            )]),
            Vec::new(),
        ),
        (
            json!([parent(
                "claude",
                json!([
                    row_state("future-agent", "unknown"),
                    row_state("claude", "child")
                ])
            )]),
            vec![SessionRow {
                children: vec![known("child")],
                ..known("parent")
            }],
        ),
    ] {
        let text = with_field(minimal_state(), "rows", rows).to_string();
        assert_eq!(read(&text).unwrap().rows, expected, "{text}");
    }
}

#[test]
fn unknown_running_providers_are_left_out() {
    let text = with_field(
        minimal_state(),
        "collapsed",
        json!({"running": {"providers": ["claude", "future-agent"], "usd": 1.5, "count": 3}}),
    )
    .to_string();
    assert_eq!(
        read(&text).unwrap().collapsed,
        Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: 1.5,
            count: 3,
        }
    );
}

#[test]
fn shares_of_unknown_agents_are_left_out() {
    let text = with_field(
        minimal_state(),
        "today_models",
        json!([
            {"label": "Opus", "provider": "claude", "usd": 1.0, "tokens": 1},
            {"label": "Future", "provider": "future-agent", "usd": 2.0, "tokens": 2},
            {"label": "GPT", "provider": "codex", "usd": 3.0, "tokens": 3},
        ]),
    )
    .to_string();
    assert_eq!(
        read(&text).unwrap().today_models,
        [
            share_of(Provider::Claude, "Opus", 1.0, 1),
            share_of(Provider::Codex, "GPT", 3.0, 3),
        ]
    );
}

#[test]
fn missing_running_providers_are_an_empty_list() {
    let text = with_field(
        minimal_state(),
        "collapsed",
        json!({"running": {"usd": 1.5, "count": 3}}),
    )
    .to_string();
    assert_eq!(
        read(&text).unwrap().collapsed,
        Collapsed::Running {
            providers: Vec::new(),
            total_usd: 1.5,
            count: 3,
        }
    );
}

#[test]
fn unknown_fields_are_ignored() {
    let row = with_field(row_state("claude", "row"), "mood", json!({"happy": [1]}));
    let state = with_field(state_with_row(row), "weather", json!(["rain", null]));
    assert_eq!(
        read(&state.to_string()).unwrap().rows,
        [SessionRow::new(Provider::Claude, "row")]
    );
}

#[test]
fn unreadable_values_are_errors() {
    let row = || row_state("claude", "row");
    let running = |fields: Value| {
        with_field(minimal_state(), "collapsed", json!({"running": fields})).to_string()
    };
    let share =
        |fields: Value| with_field(minimal_state(), "today_models", json!([fields])).to_string();
    let instant = |field: &str, millis: i64| {
        state_with_row(with_field(row(), field, json!(millis))).to_string()
    };
    assert!(read(&minimal_state().to_string()).is_ok());
    assert!(read(&state_with_row(row()).to_string()).is_ok());
    assert!(read(&instant("last_activity", NOW_MILLIS)).is_ok());
    for text in [
        String::new(),
        "{".to_string(),
        "[]".to_string(),
        "null".to_string(),
        with_field(minimal_state(), "period", json!("fortnight")).to_string(),
        without_field(minimal_state(), "today_usd").to_string(),
        without_field(minimal_state(), "week_usd").to_string(),
        running(json!({"count": 1})),
        running(json!({"usd": 1.0})),
        share(json!({"label": "Opus", "provider": "claude", "usd": 1.0})),
        share(json!({"label": "Opus", "provider": "claude", "tokens": 1})),
        share(json!({"label": "Opus", "usd": 1.0, "tokens": 1})),
        state_with_row(without_field(row(), "usd")).to_string(),
        state_with_row(without_field(row(), "tokens")).to_string(),
        instant("last_activity", i64::MAX),
        instant("running_since", i64::MIN),
    ] {
        assert!(read(&text).is_err(), "{text}");
    }
}

#[test]
fn rows_nested_too_deep_are_an_error() {
    let text = |depth| state_with_row(nested_rows(depth)).to_string();
    assert!(read(&text(20)).is_ok());
    let error = read(&text(200)).unwrap_err();
    assert!(error.to_string().contains("recursion limit"), "{error}");
}
