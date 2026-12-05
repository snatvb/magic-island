use crate::claude::record::ClaudeRecord;
use crate::island::fixtures::{
    OPUS, assert_shares_well_formed, assistant, dollars, finished, push, push_subagent,
    random_prices, running, snapshot, tz, usage, utc, within,
};
use crate::island::*;
use crate::opencode::OpenCodeAnswer;

#[test]
fn totals_split_at_local_midnight_within_the_week() {
    let mut mixed = Session::new(Provider::Claude, "mix".to_string());
    push(
        &mut mixed,
        [
            ClaudeRecord::Prompt {
                at: utc("2026-12-01T08:59:00Z"),
            },
            assistant(
                utc("2026-12-01T09:00:00Z"),
                "msg_1",
                OPUS,
                false,
                dollars(5),
            ),
            ClaudeRecord::Prompt {
                at: utc("2026-12-02T08:59:00Z"),
            },
            assistant(utc("2026-12-02T09:00:00Z"), "msg_2", OPUS, true, dollars(3)),
        ],
    );
    let snapshot = snapshot(&[mixed], &[], "2026-12-02T12:00:00Z", 0);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 3.0 });
    assert!(within(snapshot.today_usd, 3.0));
    assert!(within(snapshot.week_usd, 8.0));
    assert_eq!(snapshot.rows.len(), 1);
    assert!(within(snapshot.rows[0].cost_usd, 8.0));
}

#[test]
fn a_hidden_session_adds_money_without_a_row_and_without_running_state() {
    let visible = finished("visible", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let mut secret = running("title", OPUS, utc("2026-12-02T11:58:00Z"), 4);
    push_subagent(
        &mut secret,
        "a",
        [
            ClaudeRecord::Prompt {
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
    assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 7.0 });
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
fn unpriced_models_union_over_this_weeks_sessions() {
    let x = finished("sx", "x", utc("2026-11-30T10:00:00Z"), 1);
    let y = finished("sy", "y", utc("2026-11-30T10:01:00Z"), 1);
    let z = finished("sz", "z", utc("2026-11-29T10:00:00Z"), 1);
    let snapshot = snapshot(&[x, y, z], &[], "2026-11-30T12:00:00Z", 0);
    assert_eq!(
        snapshot.unpriced_models,
        BTreeSet::from(["x".to_string(), "y".to_string()]),
        "a model whose only answer is from last week must not be flagged"
    );
    assert_eq!(
        snapshot.models_seen,
        BTreeSet::from(["x".to_string(), "y".to_string(), "z".to_string()])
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
    assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
    assert!(within(snapshot.week_usd, 5.0));
}

#[test]
fn the_local_timezone_moves_the_day_boundary() {
    let early = finished("early", OPUS, utc("2026-11-30T22:30:00Z"), 2);
    let snapshot = snapshot(&[early], &[], "2026-12-01T08:00:00Z", 3);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 2.0 });
}

#[test]
fn today_is_the_local_date_when_utc_is_still_yesterday() {
    let early = finished("early", OPUS, utc("2026-11-30T21:30:00Z"), 2);
    let snapshot = snapshot(&[early], &[], "2026-11-30T22:30:00Z", 3);
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 2.0 });
}

#[test]
fn a_sunday_message_is_out_of_a_monday_week() {
    let sun = finished("sun", OPUS, utc("2026-11-29T23:00:00Z"), 3);
    let snapshot = snapshot(&[sun], &[], "2026-11-30T10:00:00Z", 0);
    assert!(within(snapshot.week_usd, 0.0), "{:?}", snapshot.week_usd);
    assert!(snapshot.rows.is_empty());
}

#[test]
fn a_monday_midnight_message_is_in_the_week() {
    let mon = finished("mon", OPUS, utc("2026-11-30T00:00:00Z"), 4);
    let snapshot = snapshot(&[mon], &[], "2026-12-06T12:00:00Z", 0);
    assert!(within(snapshot.week_usd, 4.0), "{:?}", snapshot.week_usd);
}

#[test]
fn week_start_is_monday_midnight_for_a_wednesday() {
    assert_eq!(
        week_start(utc("2026-11-25T06:20:00Z"), &tz(0)),
        utc("2026-11-23T00:00:00Z")
    );
}

#[test]
fn week_start_of_monday_midnight_is_itself() {
    assert_eq!(
        week_start(utc("2026-11-23T00:00:00Z"), &tz(0)),
        utc("2026-11-23T00:00:00Z")
    );
}

#[test]
fn week_start_of_sunday_evening_is_the_same_monday() {
    assert_eq!(
        week_start(utc("2026-11-29T23:59:59Z"), &tz(0)),
        utc("2026-11-23T00:00:00Z")
    );
}

#[test]
fn week_start_follows_the_local_week_ahead_of_utc() {
    assert_eq!(
        week_start(utc("2026-11-22T22:00:00Z"), &tz(3)),
        utc("2026-11-22T21:00:00Z")
    );
}

#[test]
fn week_start_follows_the_local_week_behind_utc() {
    assert_eq!(
        week_start(utc("2026-11-23T03:00:00Z"), &tz(-5)),
        utc("2026-11-16T05:00:00Z")
    );
}

#[test]
fn a_message_exactly_at_the_week_and_day_start_is_counted() {
    let at_week_start = finished("cl", OPUS, utc("2026-11-30T00:00:00Z"), 2);
    let at_day_start = finished("cl2", OPUS, utc("2026-12-02T00:00:00Z"), 1);
    let snapshot = build_snapshot(
        &[at_week_start, at_day_start],
        &[],
        &random_prices(),
        &[],
        utc("2026-12-02T12:00:00Z"),
        &tz(0),
        SpeedWindows::default(),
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
    oc.apply_opencode(&OpenCodeAnswer {
        session_id: "ses_x".to_string(),
        message_id: "m1".to_string(),
        at: utc("2026-12-02T09:00:00Z"),
        completed: Some(utc("2026-12-02T09:00:00Z")),
        model: "gateway/qwen3.8-flash-next".to_string(),
        usage: usage(1),
        reported_cost: 2.0,
    });
    oc.apply_opencode(&OpenCodeAnswer {
        session_id: "ses_x".to_string(),
        message_id: "m2".to_string(),
        at: utc("2026-12-02T09:30:00Z"),
        completed: Some(utc("2026-12-02T09:30:00Z")),
        model: "gateway/claude-opus-5-5".to_string(),
        usage: usage(dollars(1)),
        reported_cost: 0.0,
    });
    let mut cl2 = finished("cl2", OPUS, utc("2026-12-02T08:00:00Z"), 3);
    push(
        &mut cl2,
        [
            ClaudeRecord::Prompt {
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
        &[],
        &random_prices(),
        &[],
        now,
        &tz(0),
        SpeedWindows::default(),
    );
    let labelled: Vec<(&str, f64)> = snapshot
        .week_models
        .iter()
        .map(|share| (share.label.as_str(), share.usd))
        .collect();
    assert_eq!(labelled, vec![("opus", 4.0), ("qwen3.8-flash-next", 2.0)]);
}
