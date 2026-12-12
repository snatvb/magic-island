use crate::fixtures::{
    OPUS, assert_shares_well_formed, assistant, dollars, finished, finished_in, push,
    push_subagent, random_prices, running, snapshot, tz, usage, utc, within,
};
use crate::*;
use magic_island_domain::period::memory_floor;
use magic_island_domain::session::script::reported_events;
use magic_island_domain::session::script::{Script, Step};
use magic_island_domain::session::{AnswerRecord, Lane};
use magic_island_pricing::Speed;

#[test]
fn totals_split_at_local_midnight_within_the_week() {
    let mut mixed = Session::new(Provider::Claude, "mix".to_string());
    let mut mixed_script = Script::default();
    push(
        &mut mixed,
        &mut mixed_script,
        [
            Step::Prompt {
                at: utc("2026-12-01T08:59:00Z"),
            },
            assistant(
                utc("2026-12-01T09:00:00Z"),
                "msg_1",
                OPUS,
                false,
                dollars(5),
            ),
            Step::Prompt {
                at: utc("2026-12-02T08:59:00Z"),
            },
            assistant(utc("2026-12-02T09:00:00Z"), "msg_2", OPUS, true, dollars(3)),
        ],
    );
    let snapshot = snapshot(&[mixed], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(3.0) });
    assert!(within(snapshot.today_usd, 3.0));
    assert!(within(snapshot.week_usd, 8.0));
    assert_eq!(snapshot.rows.len(), 1);
    assert!(within(snapshot.rows[0].cost_usd, 3.0));
}

#[test]
fn a_hidden_session_adds_money_without_a_row_and_without_running_state() {
    let visible = finished("visible", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let mut secret = running("title", OPUS, utc("2026-12-02T11:58:00Z"), 4);
    let mut secret_script = Script::default();
    push_subagent(
        &mut secret,
        &mut secret_script,
        "a",
        [
            Step::Prompt {
                at: utc("2026-12-02T11:56:00Z"),
            },
            assistant(
                utc("2026-12-02T11:57:00Z"),
                "msg_sub",
                OPUS,
                false,
                dollars(2),
            ),
        ],
    );
    secret.set_hidden();
    let snapshot = snapshot(&[visible, secret], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(7.0) });
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].id, "visible");
    assert!(snapshot.rows[0].children.is_empty());
    assert!(within(snapshot.today_usd, 7.0), "{}", snapshot.today_usd);
    assert!(within(snapshot.week_usd, 7.0), "{}", snapshot.week_usd);
    assert_eq!(snapshot.live_tokens_per_second, None);
    assert_eq!(snapshot.combined, None);
    let agents: Vec<(&str, f64)> = snapshot
        .today_agents
        .iter()
        .map(|share| (share.label.as_str(), share.usd))
        .collect();
    assert_eq!(agents, [("Claude", 7.0)]);
    let models: Vec<(&str, f64)> = snapshot
        .today_models
        .iter()
        .map(|share| (share.label.as_str(), share.usd))
        .collect();
    assert_eq!(models, [("opus", 7.0)]);
}

#[test]
fn unpriced_models_union_over_the_last_seven_days() {
    let x = finished("sx", "x", utc("2026-11-30T10:00:00Z"), 1);
    let y = finished("sy", "y", utc("2026-11-30T10:01:00Z"), 1);
    let z = finished("sz", "z", utc("2026-11-29T10:00:00Z"), 1);
    let w = finished("sw", "w", utc("2026-11-23T10:00:00Z"), 1);
    let snapshot = snapshot(&[x, y, z, w], &[], "2026-11-30T12:00:00Z", 0);
    assert_eq!(
        snapshot.unpriced_models,
        BTreeSet::from(["x".to_string(), "y".to_string(), "z".to_string()]),
        "a Sunday answer is inside the seven days; one eight days back must not be flagged"
    );
    assert_eq!(
        snapshot.models_seen,
        BTreeSet::from([
            "x".to_string(),
            "y".to_string(),
            "z".to_string(),
            "w".to_string()
        ])
    );
    assert!(
        snapshot.reported_models.is_empty(),
        "Claude Code never prices an answer, so no model it ran may read as priced by the agent"
    );
    assert_eq!(snapshot.rows.len(), 2);
}

#[test]
fn activity_exactly_at_local_midnight_is_today() {
    let edge = finished("edge", OPUS, utc("2026-12-02T00:00:00Z"), 3);
    let snapshot = snapshot(&[edge], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.rows.len(), 1);
    assert!(within(snapshot.today_usd, 3.0));
}

#[test]
fn activity_at_yesterday_2359_is_not_today() {
    let edge = finished("edge", OPUS, utc("2026-12-01T23:59:00Z"), 5);
    let snapshot = snapshot(&[edge], &[], "2026-12-02T12:00:00Z", 0);
    assert!(snapshot.rows.is_empty());
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(0.0) });
    assert!(within(snapshot.week_usd, 5.0));
}

#[test]
fn the_local_timezone_moves_the_day_boundary() {
    let early = finished("early", OPUS, utc("2026-11-30T22:30:00Z"), 2);
    let snapshot = snapshot(&[early], &[], "2026-12-01T08:00:00Z", 3);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(2.0) });
}

#[test]
fn today_is_the_local_date_when_utc_is_still_yesterday() {
    let early = finished("early", OPUS, utc("2026-11-30T21:30:00Z"), 2);
    let snapshot = snapshot(&[early], &[], "2026-11-30T22:30:00Z", 3);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { usd: Some(2.0) });
}

#[test]
fn a_sunday_message_stays_in_the_seven_days_on_a_monday() {
    let sun = finished("sun", OPUS, utc("2026-11-29T23:00:00Z"), 3);
    let snapshot = snapshot(&[sun], &[], "2026-11-30T10:00:00Z", 0);
    assert!(within(snapshot.week_usd, 3.0), "{:?}", snapshot.week_usd);
    assert!(snapshot.rows.is_empty());
}

#[test]
fn the_seven_day_window_opens_at_local_midnight_six_days_back() {
    let one_second_early = finished("early", OPUS, utc("2026-11-25T23:59:59Z"), 2);
    let at_start = finished("start", OPUS, utc("2026-11-26T00:00:00Z"), 4);
    let snapshot = snapshot(
        &[one_second_early, at_start],
        &[],
        "2026-12-02T12:00:00Z",
        0,
    );
    assert!(within(snapshot.week_usd, 4.0), "{:?}", snapshot.week_usd);
}

#[test]
fn a_monday_midnight_message_is_in_the_week() {
    let mon = finished("mon", OPUS, utc("2026-11-30T00:00:00Z"), 4);
    let snapshot = snapshot(&[mon], &[], "2026-12-06T12:00:00Z", 0);
    assert!(within(snapshot.week_usd, 4.0), "{:?}", snapshot.week_usd);
}

#[test]
fn memory_floor_is_local_midnight_six_days_back() {
    let cases = [
        ("2026-11-25T06:20:00Z", 0, "2026-11-19T00:00:00Z"),
        ("2026-11-23T00:00:00Z", 0, "2026-11-17T00:00:00Z"),
        ("2026-11-29T23:59:59Z", 0, "2026-11-23T00:00:00Z"),
        ("2026-11-22T22:00:00Z", 3, "2026-11-16T21:00:00Z"),
        ("2026-11-23T03:00:00Z", -5, "2026-11-16T05:00:00Z"),
    ];
    for (now, hours, floor) in cases {
        assert_eq!(
            memory_floor(utc(now), &tz(hours)),
            utc(floor),
            "{now} in UTC{hours:+}"
        );
    }
}

#[test]
fn a_message_exactly_at_the_seven_day_and_day_start_is_counted() {
    let at_week_start = finished("cl", OPUS, utc("2026-11-26T00:00:00Z"), 2);
    let at_day_start = finished("cl2", OPUS, utc("2026-12-02T00:00:00Z"), 1);
    let snapshot = build_snapshot(
        &[at_week_start, at_day_start],
        SnapshotInput {
            links: &[],
            prices: &random_prices(),
            limits: SnapshotLimits::default(),
            now: utc("2026-12-02T12:00:00Z"),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    );
    assert!(
        (snapshot.week_usd - 3.0).abs() < 1e-9,
        "{}",
        snapshot.week_usd
    );
    assert_shares_well_formed(&snapshot.week_models, snapshot.week_usd, "week");
    assert_shares_well_formed(&snapshot.today_models, snapshot.today_usd, "today");
}

#[test]
fn claude_and_opencode_labels_merge_by_short_name() {
    let now = utc("2026-12-02T12:00:00Z");
    let claude = finished("cl", "qwen3.8-flash-next", utc("2026-12-02T10:00:00Z"), 0);
    let mut oc = Session::new(Provider::OpenCode, "ses_x".to_string());
    oc.apply_events(reported_events(
        AnswerRecord {
            lane: Lane::Main,
            key: "m1".to_string(),
            at: utc("2026-12-02T09:00:00Z"),
            model: "gateway/qwen3.8-flash-next".to_string(),
            speed: Speed::Standard,
            usage: usage(1),
            reported_cost: Some(2.0),
            started: Some(utc("2026-12-02T09:00:00Z")),
            completed: Some(utc("2026-12-02T09:00:00Z")),
        },
        None,
    ));
    oc.apply_events(reported_events(
        AnswerRecord {
            lane: Lane::Main,
            key: "m2".to_string(),
            at: utc("2026-12-02T09:30:00Z"),
            model: "gateway/claude-opus-5-5".to_string(),
            speed: Speed::Standard,
            usage: usage(dollars(1)),
            reported_cost: None,
            started: Some(utc("2026-12-02T09:30:00Z")),
            completed: Some(utc("2026-12-02T09:30:00Z")),
        },
        None,
    ));
    let mut cl2_script = Script::default();
    let mut cl2 = finished_in(&mut cl2_script, "cl2", OPUS, utc("2026-12-02T08:00:00Z"), 3);
    push(
        &mut cl2,
        &mut cl2_script,
        [
            Step::Prompt {
                at: utc("2026-12-02T08:30:00Z"),
            },
            assistant(
                utc("2026-12-02T08:31:00Z"),
                "msg_q",
                "qwen3.8-flash-next",
                true,
                dollars(5),
            ),
        ],
    );
    let snapshot = build_snapshot(
        &[claude, oc, cl2],
        SnapshotInput {
            links: &[],
            prices: &random_prices(),
            limits: SnapshotLimits::default(),
            now,
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    );
    let labelled: Vec<(&str, f64)> = snapshot
        .week_models
        .iter()
        .map(|share| (share.label.as_str(), share.usd))
        .collect();
    assert_eq!(labelled, vec![("opus", 4.0), ("qwen3.8-flash-next", 2.0)]);
}
