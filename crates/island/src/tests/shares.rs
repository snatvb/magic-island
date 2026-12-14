use crate::fixtures::{
    OPUS, answer, assistant, dollars, finished, labels, push, share_prices, share_snapshot,
    share_sum, token_sum, tokens, tz, utc, within,
};
use crate::*;
use magic_island_domain::period::Period;
use magic_island_domain::session::script::reported_events;
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, SessionEvent, SessionTotals};
use magic_island_pricing::CacheReads;
use magic_island_pricing::{ModelPrice, PriceSettings, Speed, TokenUsage};
use magic_island_settings::SpeedWindows;

#[test]
fn model_shares_split_the_seven_day_money_by_model_and_sum_to_the_totals() {
    let mut session = Session::new(Provider::Claude, "mix".to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: utc("2026-12-02T09:58:00Z"),
            },
            assistant(
                utc("2026-12-02T09:59:00Z"),
                "msg_unpriced",
                "qwen3.8-flash-next",
                true,
                dollars(1),
            ),
            Step::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant(utc("2026-12-02T10:00:00Z"), "msg_1", OPUS, true, dollars(1)),
            Step::Prompt {
                at: utc("2026-11-30T09:59:00Z"),
            },
            assistant(
                utc("2026-11-30T10:00:00Z"),
                "msg_2",
                "claude-sonnet-5-5",
                true,
                dollars(1),
            ),
            Step::Prompt {
                at: utc("2026-11-27T09:59:00Z"),
            },
            assistant(
                utc("2026-11-27T10:00:00Z"),
                "msg_3",
                "claude-haiku-5-5",
                true,
                dollars(1),
            ),
        ],
    );
    let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
    assert_eq!(
        labels(&snapshot.week_models),
        ["haiku", "opus", "sonnet", "qwen3.8-flash-next"]
    );
    assert!(within(share_sum(&snapshot.week_models), 3.0));
    assert!(
        within(share_sum(&snapshot.week_models), snapshot.week_usd),
        "{:?}",
        snapshot.week_usd
    );
    assert_eq!(
        labels(&snapshot.today_models),
        ["opus", "qwen3.8-flash-next"]
    );
    assert!(within(
        share_sum(&snapshot.today_models),
        snapshot.today_usd
    ));
}

#[test]
fn model_shares_merge_by_short_label_and_order_by_money_then_label() {
    let mut session = Session::new(Provider::Claude, "mixed".to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant(utc("2026-12-02T10:00:00Z"), "msg_1", OPUS, true, dollars(2)),
            Step::Prompt {
                at: utc("2026-12-01T09:59:00Z"),
            },
            assistant(
                utc("2026-12-01T10:00:00Z"),
                "msg_2",
                "vendor/claude-opus-5-5-beta",
                true,
                dollars(1),
            ),
            Step::Prompt {
                at: utc("2026-12-01T10:59:00Z"),
            },
            assistant(
                utc("2026-12-01T11:00:00Z"),
                "msg_3",
                "claude-sonnet-5-5",
                true,
                dollars(2),
            ),
            Step::Prompt {
                at: utc("2026-12-01T11:59:00Z"),
            },
            assistant(
                utc("2026-12-01T12:00:00Z"),
                "msg_4",
                "claude-haiku-5-5",
                true,
                dollars(3),
            ),
        ],
    );
    let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
    assert_eq!(labels(&snapshot.week_models), ["haiku", "opus", "sonnet"]);
    let usds: Vec<f64> = snapshot.week_models.iter().map(|share| share.usd).collect();
    assert_eq!(usds, vec![3.0, 3.0, 2.0]);
    assert!(within(share_sum(&snapshot.week_models), snapshot.week_usd));
}

#[test]
fn opencode_week_shares_follow_the_model_of_each_answer() {
    let mut session = Session::new(Provider::OpenCode, "ses_oc".to_string());
    session.apply_events(reported_events(
        answer(
            "gateway/claude-opus-5-5",
            "m1",
            utc("2026-12-02T10:00:00Z"),
            1,
        ),
        None,
    ));
    session.apply_events(reported_events(
        answer(
            "gateway/claude-sonnet-5-5",
            "m2",
            utc("2026-11-26T00:00:00Z"),
            1,
        ),
        None,
    ));
    session.apply_events(reported_events(
        answer(
            "gateway/claude-haiku-5-5",
            "m3",
            utc("2026-11-25T23:59:59Z"),
            4,
        ),
        None,
    ));
    let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
    assert_eq!(labels(&snapshot.week_models), ["opus", "sonnet"]);
    assert!(within(share_sum(&snapshot.week_models), snapshot.week_usd));
    assert!(within(snapshot.week_usd, 2.0));
    assert_eq!(labels(&snapshot.today_models), ["opus"]);
}

#[test]
fn today_shares_use_the_answers_money_never_the_agents_session_total() {
    let mut session = Session::new(Provider::OpenCode, "ses_oc".to_string());
    session.apply_events(reported_events(
        answer(
            "gateway/claude-opus-5-5",
            "m1",
            utc("2026-12-02T10:00:00Z"),
            1,
        ),
        None,
    ));
    session.apply_events(reported_events(
        answer(
            "gateway/claude-sonnet-5-5",
            "m2",
            utc("2026-11-30T10:00:00Z"),
            1,
        ),
        None,
    ));
    session.apply_event(SessionEvent::Totals {
        lane: Lane::Main,
        totals: Some(SessionTotals {
            model: None,
            reported_cost: 9.0,
        }),
    });
    let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert!(
        within(snapshot.rows[0].cost_usd, 1.0),
        "the row shows the money of the period, {:?}",
        snapshot.rows[0].cost_usd
    );
    assert!(within(snapshot.week_usd, 2.0));
    assert_eq!(labels(&snapshot.week_models), ["opus", "sonnet"]);
    assert!(within(share_sum(&snapshot.week_models), snapshot.week_usd));
}

#[test]
fn agent_shares_split_both_windows_between_claude_and_opencode() {
    let claude = finished("cl", OPUS, utc("2026-12-02T10:00:00Z"), 2);
    let mut oc = Session::new(Provider::OpenCode, "ses_oc".to_string());
    oc.apply_events(reported_events(
        answer(
            "gateway/claude-opus-5-5",
            "m1",
            utc("2026-12-01T10:00:00Z"),
            2,
        ),
        None,
    ));
    oc.apply_events(reported_events(
        answer(
            "gateway/claude-sonnet-5-5",
            "m2",
            utc("2026-12-02T09:00:00Z"),
            1,
        ),
        None,
    ));
    let snapshot = share_snapshot(&[claude, oc], "2026-12-02T12:00:00Z");
    assert_eq!(labels(&snapshot.week_agents), ["OpenCode", "Claude"]);
    let week_usds: Vec<f64> = snapshot.week_agents.iter().map(|share| share.usd).collect();
    assert_eq!(week_usds, vec![3.0, 2.0]);
    assert!(within(share_sum(&snapshot.week_agents), snapshot.week_usd));
    assert_eq!(labels(&snapshot.today_agents), ["Claude", "OpenCode"]);
    assert!(within(
        share_sum(&snapshot.today_agents),
        snapshot.today_usd
    ));
    assert!(within(snapshot.today_usd, 3.0));
}

fn assistant_full(at: DateTime<Utc>, message_id: &str, model: &str, usage: TokenUsage) -> Step {
    Step::Reply(Reply {
        at,
        key: message_id.to_string(),
        model: model.to_string(),
        closes: true,
        usage,
        speed: Speed::Standard,
    })
}

fn whole_memory_snapshot(sessions: &[Session], cache_reads: CacheReads) -> IslandSnapshot {
    build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices: &share_prices(),
            limits: SnapshotLimits::default(),
            now: utc("2026-12-02T12:00:00Z"),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory {
                since: DateTime::<Utc>::MIN_UTC,
                whole: true,
            },
            cache_reads,
        },
    )
}

#[test]
fn token_shares_count_cache_reads_by_choice_and_the_lists_stay_ordered_by_money() {
    let mut session = Session::new(Provider::Claude, "tok".to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant_full(
                utc("2026-12-02T10:00:00Z"),
                "msg_opus",
                OPUS,
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
            Step::Prompt {
                at: utc("2026-12-01T09:59:00Z"),
            },
            assistant_full(
                utc("2026-12-01T10:00:00Z"),
                "msg_sonnet",
                "claude-sonnet-5-5",
                tokens(10_000, 0, 0, 0, 0),
            ),
        ],
    );
    let sessions = [session];
    for (cache_reads, opus) in [
        (CacheReads::Skipped, 10_500),
        (CacheReads::Counted, 1_010_500),
    ] {
        let snapshot = whole_memory_snapshot(&sessions, cache_reads);
        for models in [&snapshot.week_models, &snapshot.month_models] {
            assert_eq!(labels(models), ["sonnet", "opus"], "{cache_reads:?}");
            let counted: Vec<u64> = models.iter().map(|share| share.tokens).collect();
            assert_eq!(counted, vec![10_000, opus], "{cache_reads:?}");
        }
        assert_eq!(token_sum(&snapshot.week_agents), 10_000 + opus);
        assert_eq!(token_sum(&snapshot.month_agents), 10_000 + opus);
        assert_eq!(token_sum(&snapshot.today_models), opus);
        assert_eq!(token_sum(&snapshot.today_agents), opus);
    }
}

#[test]
fn token_shares_keep_a_zero_money_unpriced_model() {
    let mut session = Session::new(Provider::Claude, "mixed".to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: utc("2026-12-02T09:58:00Z"),
            },
            assistant(
                utc("2026-12-02T09:59:00Z"),
                "msg_free",
                "qwen3.8-flash-next",
                true,
                dollars(1),
            ),
            Step::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant(
                utc("2026-12-02T10:00:00Z"),
                "msg_opus",
                OPUS,
                true,
                dollars(2),
            ),
        ],
    );
    let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
    assert_eq!(
        labels(&snapshot.week_models),
        ["opus", "qwen3.8-flash-next"]
    );
    assert!(within(snapshot.week_models[0].usd, 2.0));
    assert_eq!(snapshot.week_models[0].tokens, dollars(2));
    assert_eq!(snapshot.week_models[1].usd, 0.0);
    assert_eq!(snapshot.week_models[1].tokens, dollars(1));
    assert_eq!(labels(&snapshot.week_agents), ["Claude"]);
    assert_eq!(snapshot.week_agents[0].tokens, dollars(3));
}

fn grouped_prices() -> PriceTable {
    let mut prices = share_prices();
    prices.set_price_settings(PriceSettings {
        prices: std::collections::BTreeMap::from([(
            "local".to_string(),
            ModelPrice {
                input: 1.0,
                ..ModelPrice::default()
            }
            .into(),
        )]),
        groups: std::collections::BTreeMap::from([(
            "local".to_string(),
            vec![OPUS.to_string(), "claude-sonnet-5-5".to_string()],
        )]),
    });
    prices
}

fn mixed_group_session() -> Session {
    let mut session = Session::new(Provider::Claude, "mixed".to_string());
    let mut script = Script::default();
    push(
        &mut session,
        &mut script,
        [
            Step::Prompt {
                at: utc("2026-12-02T09:59:00Z"),
            },
            assistant(utc("2026-12-02T10:00:00Z"), "msg_1", OPUS, true, dollars(1)),
            Step::Prompt {
                at: utc("2026-12-01T09:59:00Z"),
            },
            assistant(
                utc("2026-12-01T10:00:00Z"),
                "msg_2",
                "claude-sonnet-5-5",
                true,
                dollars(1),
            ),
        ],
    );
    session
}

fn group_snapshot(session: &Session, now: &str, period: Period) -> crate::IslandSnapshot {
    let prices = grouped_prices();
    build_snapshot(
        [session],
        SnapshotInput {
            links: &[],
            prices: &prices,
            limits: SnapshotLimits::default(),
            now: utc(now),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period,
            ledger: None,
            memory: Memory {
                since: DateTime::<Utc>::MIN_UTC,
                whole: true,
            },
            cache_reads: CacheReads::default(),
        },
    )
}

#[test]
fn group_members_merge_into_one_share_sector() {
    let session = mixed_group_session();
    let snapshot = group_snapshot(&session, "2026-12-02T12:00:00Z", Period::default());
    assert_eq!(labels(&snapshot.week_models), ["local"]);
    assert!(within(share_sum(&snapshot.week_models), 2.0));
    assert_eq!(token_sum(&snapshot.week_models), dollars(2));
}

#[test]
fn group_members_merge_into_one_month_sector() {
    let session = mixed_group_session();
    let snapshot = group_snapshot(&session, "2026-12-02T12:00:00Z", Period::Days30);
    assert_eq!(labels(&snapshot.month_models), ["local"]);
    assert!(within(share_sum(&snapshot.month_models), 2.0));
}
