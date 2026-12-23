use std::collections::BTreeSet;

use chrono::{DateTime, Duration, FixedOffset, Utc};
use magic_island_domain::period::{Period, PeriodWindow};
use magic_island_domain::session::script::{Reply, Script, Step, reported_events};
use magic_island_domain::session::{
    AnswerRecord, Lane, Provider, Session, SessionEvent, SessionTotals,
};
use magic_island_island::{IslandSnapshot, Share, SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::Memory;
use magic_island_pricing::{
    CacheReads, ModelPrice, PriceOverride, PriceSettings, PriceTable, Speed, TokenUsage,
};
use magic_island_settings::SpeedWindows;
use shares::{claude_share, opencode_share};

#[path = "support/shares.rs"]
mod shares;

const NOW: &str = "2026-12-16T12:00:00Z";
const HAIKU: &str = "claude-haiku-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const OPUS: &str = "claude-opus-5-5";
const MYSTERY: &str = "gateway/mystery-1";

struct Windows {
    now: DateTime<Utc>,
    today: PeriodWindow,
    week: PeriodWindow,
}

impl Windows {
    fn ago(&self, delta: Duration) -> DateTime<Utc> {
        self.now - delta
    }
}

struct Case {
    name: &'static str,
    offset_hours: i32,
    prices: fn() -> PriceTable,
    cache_reads: CacheReads,
    sessions: fn(&Windows) -> Vec<Session>,
    expected: Expected,
}

struct Expected {
    today_usd: f64,
    week_usd: f64,
    today_models: Vec<Share>,
    week_models: Vec<Share>,
    today_agents: Vec<Share>,
    week_agents: Vec<Share>,
    unpriced_models: &'static [&'static str],
    models_seen: &'static [&'static str],
    reported_models: &'static [&'static str],
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| name.to_string()).collect()
}

fn usage(input: u64, output: u64, cache_read: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        ..TokenUsage::default()
    }
}

fn reply(
    session: &mut Session,
    script: &mut Script,
    at: DateTime<Utc>,
    key: &str,
    model: &str,
    usage: TokenUsage,
) {
    session.apply_events(script.events(
        &Lane::Main,
        Step::Reply(Reply {
            at,
            key: key.to_string(),
            model: model.to_string(),
            closes: true,
            usage,
            speed: Speed::Standard,
        }),
    ));
}

fn reported(session: &mut Session, at: DateTime<Utc>, key: &str, model: &str, cost: f64) {
    let record = AnswerRecord {
        lane: Lane::Main,
        key: key.to_string(),
        at,
        model: model.to_string(),
        speed: Speed::Standard,
        usage: usage(1_000, 100, 0),
        reported_cost: Some(cost),
        started: None,
        completed: Some(at),
    };
    session.apply_events(reported_events(record, None));
}

fn embedded() -> PriceTable {
    PriceTable::embedded()
}

fn grouped() -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_price_settings(PriceSettings {
        prices: [(
            "fleet".to_string(),
            PriceOverride::from(ModelPrice {
                input: 1.0,
                ..ModelPrice::default()
            }),
        )]
        .into_iter()
        .collect(),
        groups: [(
            "fleet".to_string(),
            vec![HAIKU.to_string(), SONNET.to_string()],
        )]
        .into_iter()
        .collect(),
    });
    table
}

fn edges(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "edges".to_string());
    let mut script = Script::default();
    let (today, week) = (w.today, w.week);
    reply(
        &mut session,
        &mut script,
        week.start - Duration::seconds(1),
        "m0",
        HAIKU,
        usage(1_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        week.start,
        "m1",
        HAIKU,
        usage(2_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        today.start - Duration::seconds(1),
        "m2",
        SONNET,
        usage(3_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        today.start,
        "m3",
        HAIKU,
        usage(4_000_000, 1_000, 0),
    );
    reply(
        &mut session,
        &mut script,
        today.end - Duration::seconds(1),
        "m4",
        SONNET,
        usage(5_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        today.end,
        "m5",
        HAIKU,
        usage(6_000_000, 0, 0),
    );
    let mut floor = Session::new(Provider::Claude, "floor".to_string());
    let mut floor_script = Script::default();
    reply(
        &mut floor,
        &mut floor_script,
        week.start,
        "x2",
        "exact-floor",
        usage(300_000, 0, 0),
    );
    let mut mystery = Session::new(Provider::Claude, "mystery".to_string());
    let mut mystery_script = Script::default();
    reply(
        &mut mystery,
        &mut mystery_script,
        week.start - Duration::seconds(1),
        "x0",
        "old-mystery",
        usage(700_000, 0, 0),
    );
    reply(
        &mut mystery,
        &mut mystery_script,
        week.start + Duration::days(1),
        "x1",
        "new-mystery",
        usage(800_000, 0, 0),
    );
    vec![session, floor, mystery]
}

fn seen_only_outside_week(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "old".to_string());
    let mut script = Script::default();
    reply(
        &mut session,
        &mut script,
        w.ago(Duration::days(10)),
        "o1",
        OPUS,
        usage(1_000_000, 0, 0),
    );
    vec![session]
}

fn user_group(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "fleet".to_string());
    let mut script = Script::default();
    let at = w.ago(Duration::hours(1));
    reply(
        &mut session,
        &mut script,
        at,
        "g1",
        HAIKU,
        usage(1_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "g2",
        SONNET,
        usage(2_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "g3",
        OPUS,
        usage(3_000_000, 0, 0),
    );
    vec![session]
}

fn family_match(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "family".to_string());
    let mut script = Script::default();
    let at = w.ago(Duration::hours(1));
    reply(
        &mut session,
        &mut script,
        at,
        "f1",
        "Vendor/Claude-SONNET-9.1-Preview",
        usage(1_000_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "f2",
        "anthropic/claude-haiku-5-5",
        usage(1_000_000, 0, 0),
    );
    vec![session]
}

fn reported_by_agent(w: &Windows) -> Vec<Session> {
    let mut opencode = Session::new(Provider::OpenCode, "ses_totals".to_string());
    opencode.apply_event(SessionEvent::Totals {
        lane: Lane::Main,
        totals: Some(SessionTotals {
            model: Some(MYSTERY.to_string()),
            reported_cost: 1.5,
        }),
    });
    reported(
        &mut opencode,
        w.ago(Duration::hours(1)),
        "r1",
        MYSTERY,
        0.25,
    );
    reported(
        &mut opencode,
        w.week.start - Duration::days(1),
        "r0",
        "gateway/old-report",
        0.5,
    );
    reported(
        &mut opencode,
        w.week.start,
        "r2",
        "gateway/edge-report",
        0.125,
    );
    let mut claude = Session::new(Provider::Claude, "priced".to_string());
    reported(&mut claude, w.ago(Duration::hours(2)), "p1", HAIKU, 0.7);
    vec![opencode, claude]
}

fn cache_heavy(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "cache".to_string());
    let mut script = Script::default();
    reply(
        &mut session,
        &mut script,
        w.ago(Duration::hours(1)),
        "c1",
        HAIKU,
        usage(1_000, 500, 200_000),
    );
    vec![session]
}

fn grouped_three() -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_price_settings(PriceSettings {
        prices: [(
            "fleet".to_string(),
            PriceOverride::from(ModelPrice {
                input: 0.37,
                ..ModelPrice::default()
            }),
        )]
        .into_iter()
        .collect(),
        groups: [(
            "fleet".to_string(),
            vec![HAIKU.to_string(), SONNET.to_string(), OPUS.to_string()],
        )]
        .into_iter()
        .collect(),
    });
    table
}

fn float_order(w: &Windows) -> Vec<Session> {
    let mut first = Session::new(Provider::Claude, "order_a".to_string());
    let mut first_script = Script::default();
    let models = [OPUS, HAIKU, SONNET];
    for index in 0..7 {
        let at = w.ago(Duration::minutes((index as i64 + 1) * 5));
        reply(
            &mut first,
            &mut first_script,
            at,
            &format!("a{index}"),
            models[index % 3],
            usage(1_000_003 + 7_919 * index as u64, 0, 0),
        );
    }
    let mut second = Session::new(Provider::Claude, "order_b".to_string());
    let mut second_script = Script::default();
    let pair = [SONNET, OPUS];
    for index in 0..5 {
        let at = w.ago(Duration::minutes((index as i64 + 1) * 11));
        reply(
            &mut second,
            &mut second_script,
            at,
            &format!("b{index}"),
            pair[index % 2],
            usage(999_983 * (index as u64 + 1), 0, 0),
        );
    }
    vec![first, second]
}

fn grouped_huge() -> PriceTable {
    let mut table = PriceTable::embedded();
    table.set_price_settings(PriceSettings {
        prices: [(
            "fleet".to_string(),
            PriceOverride::from(ModelPrice {
                input: 1_000.0,
                ..ModelPrice::default()
            }),
        )]
        .into_iter()
        .collect(),
        groups: [(
            "fleet".to_string(),
            vec![HAIKU.to_string(), OPUS.to_string(), SONNET.to_string()],
        )]
        .into_iter()
        .collect(),
    });
    table
}

fn huge_order(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "huge".to_string());
    let mut script = Script::default();
    let at = w.ago(Duration::hours(1));
    reply(
        &mut session,
        &mut script,
        at,
        "h1",
        HAIKU,
        usage(1_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "h2",
        OPUS,
        usage(1_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "h3",
        SONNET,
        usage(9_007_199_254_740_992_000, 0, 0),
    );
    vec![session]
}

fn model_message_order(w: &Windows) -> Vec<Session> {
    let mut session = Session::new(Provider::Claude, "message_order".to_string());
    let mut script = Script::default();
    let at = w.ago(Duration::hours(1));
    reply(
        &mut session,
        &mut script,
        at,
        "q1",
        SONNET,
        usage(1_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "q2",
        SONNET,
        usage(1_000, 0, 0),
    );
    reply(
        &mut session,
        &mut script,
        at,
        "q3",
        SONNET,
        usage(9_007_199_254_740_992_000, 0, 0),
    );
    vec![session]
}

fn no_sessions(_: &Windows) -> Vec<Session> {
    Vec::new()
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "window edges and mystery model before and after the week start",
            offset_hours: 3,
            prices: embedded,
            cache_reads: CacheReads::Counted,
            sessions: edges,
            expected: Expected {
                today_usd: 12.0025,
                week_usd: 19.0025,
                today_models: vec![
                    claude_share("sonnet", 10.0, 5_000_000),
                    claude_share("haiku", 2.0025, 4_001_000),
                ],
                week_models: vec![
                    claude_share("sonnet", 16.0, 8_000_000),
                    claude_share("haiku", 3.0025, 6_001_000),
                    claude_share("exact-floor", 0.0, 300_000),
                    claude_share("new-mystery", 0.0, 800_000),
                ],
                today_agents: vec![claude_share("Claude", 12.0025, 9_001_000)],
                week_agents: vec![claude_share("Claude", 19.0025, 15_101_000)],
                unpriced_models: &["exact-floor", "new-mystery"],
                models_seen: &[
                    "claude-haiku-5-5",
                    "claude-sonnet-5-5",
                    "exact-floor",
                    "new-mystery",
                    "old-mystery",
                ],
                reported_models: &[],
            },
        },
        Case {
            name: "model seen only outside the week",
            offset_hours: 0,
            prices: embedded,
            cache_reads: CacheReads::Counted,
            sessions: seen_only_outside_week,
            expected: Expected {
                today_usd: 0.0,
                week_usd: 0.0,
                today_models: vec![],
                week_models: vec![],
                today_agents: vec![],
                week_agents: vec![],
                unpriced_models: &[],
                models_seen: &["claude-opus-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "user price group labels its members",
            offset_hours: 0,
            prices: grouped,
            cache_reads: CacheReads::Counted,
            sessions: user_group,
            expected: Expected {
                today_usd: 15.0,
                week_usd: 15.0,
                today_models: vec![
                    claude_share("opus", 12.0, 3_000_000),
                    claude_share("fleet", 3.0, 3_000_000),
                ],
                week_models: vec![
                    claude_share("opus", 12.0, 3_000_000),
                    claude_share("fleet", 3.0, 3_000_000),
                ],
                today_agents: vec![claude_share("Claude", 15.0, 6_000_000)],
                week_agents: vec![claude_share("Claude", 15.0, 6_000_000)],
                unpriced_models: &[],
                models_seen: &["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "family matched models take the family label",
            offset_hours: 0,
            prices: embedded,
            cache_reads: CacheReads::Counted,
            sessions: family_match,
            expected: Expected {
                today_usd: 2.5,
                week_usd: 2.5,
                today_models: vec![
                    claude_share("sonnet", 2.0, 1_000_000),
                    claude_share("haiku", 0.5, 1_000_000),
                ],
                week_models: vec![
                    claude_share("sonnet", 2.0, 1_000_000),
                    claude_share("haiku", 0.5, 1_000_000),
                ],
                today_agents: vec![claude_share("Claude", 2.5, 2_000_000)],
                week_agents: vec![claude_share("Claude", 2.5, 2_000_000)],
                unpriced_models: &[],
                models_seen: &[
                    "Vendor/Claude-SONNET-9.1-Preview",
                    "anthropic/claude-haiku-5-5",
                ],
                reported_models: &[],
            },
        },
        Case {
            name: "agent reported costs and session totals",
            offset_hours: 0,
            prices: embedded,
            cache_reads: CacheReads::Counted,
            sessions: reported_by_agent,
            expected: Expected {
                today_usd: 0.949999988079071,
                week_usd: 1.074999988079071,
                today_models: vec![
                    claude_share("haiku", 0.699999988079071, 1_100),
                    opencode_share("mystery-1", 0.25, 1_100),
                ],
                week_models: vec![
                    claude_share("haiku", 0.699999988079071, 1_100),
                    opencode_share("mystery-1", 0.25, 1_100),
                    opencode_share("edge-report", 0.125, 1_100),
                ],
                today_agents: vec![
                    claude_share("Claude", 0.699999988079071, 1_100),
                    opencode_share("OpenCode", 0.25, 1_100),
                ],
                week_agents: vec![
                    claude_share("Claude", 0.699999988079071, 1_100),
                    opencode_share("OpenCode", 0.375, 2_200),
                ],
                unpriced_models: &[],
                models_seen: &[
                    "claude-haiku-5-5",
                    "gateway/edge-report",
                    "gateway/mystery-1",
                    "gateway/old-report",
                ],
                reported_models: &[
                    "claude-haiku-5-5",
                    "gateway/edge-report",
                    "gateway/mystery-1",
                ],
            },
        },
        Case {
            name: "cache reads counted",
            offset_hours: 0,
            prices: embedded,
            cache_reads: CacheReads::Counted,
            sessions: cache_heavy,
            expected: Expected {
                today_usd: 0.01175,
                week_usd: 0.01175,
                today_models: vec![claude_share("haiku", 0.01175, 201_500)],
                week_models: vec![claude_share("haiku", 0.01175, 201_500)],
                today_agents: vec![claude_share("Claude", 0.01175, 201_500)],
                week_agents: vec![claude_share("Claude", 0.01175, 201_500)],
                unpriced_models: &[],
                models_seen: &["claude-haiku-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "cache reads skipped",
            offset_hours: 0,
            prices: embedded,
            cache_reads: CacheReads::Skipped,
            sessions: cache_heavy,
            expected: Expected {
                today_usd: 0.01175,
                week_usd: 0.01175,
                today_models: vec![claude_share("haiku", 0.01175, 1_500)],
                week_models: vec![claude_share("haiku", 0.01175, 1_500)],
                today_agents: vec![claude_share("Claude", 0.01175, 1_500)],
                week_agents: vec![claude_share("Claude", 0.01175, 1_500)],
                unpriced_models: &[],
                models_seen: &["claude-haiku-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "group members summed in model id order across sessions",
            offset_hours: 0,
            prices: grouped_three,
            cache_reads: CacheReads::Counted,
            sessions: float_order,
            expected: Expected {
                today_usd: 8.20144405,
                week_usd: 8.20144405,
                today_models: vec![claude_share("fleet", 8.20144405, 22_166_065)],
                week_models: vec![claude_share("fleet", 8.20144405, 22_166_065)],
                today_agents: vec![claude_share("Claude", 8.20144405, 22_166_065)],
                week_agents: vec![claude_share("Claude", 8.20144405, 22_166_065)],
                unpriced_models: &[],
                models_seen: &["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "group sums add in model id order",
            offset_hours: 0,
            prices: grouped_huge,
            cache_reads: CacheReads::Counted,
            sessions: huge_order,
            expected: Expected {
                today_usd: 9_007_199_254_740_994.0,
                week_usd: 9_007_199_254_740_994.0,
                today_models: vec![claude_share(
                    "fleet",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                week_models: vec![claude_share(
                    "fleet",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                today_agents: vec![claude_share(
                    "Claude",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                week_agents: vec![claude_share(
                    "Claude",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                unpriced_models: &[],
                models_seen: &["claude-haiku-5-5", "claude-opus-5-5", "claude-sonnet-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "messages of one model summed in message order",
            offset_hours: 0,
            prices: grouped_huge,
            cache_reads: CacheReads::Counted,
            sessions: model_message_order,
            expected: Expected {
                today_usd: 9_007_199_254_740_994.0,
                week_usd: 9_007_199_254_740_994.0,
                today_models: vec![claude_share(
                    "fleet",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                week_models: vec![claude_share(
                    "fleet",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                today_agents: vec![claude_share(
                    "Claude",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                week_agents: vec![claude_share(
                    "Claude",
                    9_007_199_254_740_994.0,
                    9_007_199_254_740_994_000,
                )],
                unpriced_models: &[],
                models_seen: &["claude-sonnet-5-5"],
                reported_models: &[],
            },
        },
        Case {
            name: "no sessions",
            offset_hours: 0,
            prices: embedded,
            cache_reads: CacheReads::Counted,
            sessions: no_sessions,
            expected: Expected {
                today_usd: 0.0,
                week_usd: 0.0,
                today_models: vec![],
                week_models: vec![],
                today_agents: vec![],
                week_agents: vec![],
                unpriced_models: &[],
                models_seen: &[],
                reported_models: &[],
            },
        },
    ]
}

fn snapshot(case: &Case) -> IslandSnapshot {
    let tz = FixedOffset::east_opt(case.offset_hours * 3600).expect("valid offset");
    let now = DateTime::parse_from_rfc3339(NOW)
        .expect("valid timestamp")
        .with_timezone(&Utc);
    let windows = Windows {
        now,
        today: Period::Today.window(now, &tz),
        week: Period::Days7.window(now, &tz),
    };
    let sessions = (case.sessions)(&windows);
    let prices = (case.prices)();
    build_snapshot(
        sessions.iter(),
        SnapshotInput {
            links: &[],
            prices: &prices,
            limits: SnapshotLimits::default(),
            now,
            tz: &tz,
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: case.cache_reads,
        },
    )
}

#[test]
fn snapshot_totals_and_sets_match_the_locked_values() {
    for case in cases() {
        let actual = snapshot(&case);
        let expected = &case.expected;
        let name = case.name;
        assert_eq!(actual.today_usd, expected.today_usd, "{name}: today_usd");
        assert_eq!(actual.week_usd, expected.week_usd, "{name}: week_usd");
        assert_eq!(
            actual.today_models, expected.today_models,
            "{name}: today_models"
        );
        assert_eq!(
            actual.week_models, expected.week_models,
            "{name}: week_models"
        );
        assert_eq!(
            actual.today_agents, expected.today_agents,
            "{name}: today_agents"
        );
        assert_eq!(
            actual.week_agents, expected.week_agents,
            "{name}: week_agents"
        );
        assert_eq!(
            actual.unpriced_models,
            names(expected.unpriced_models),
            "{name}: unpriced_models"
        );
        assert_eq!(
            actual.models_seen,
            names(expected.models_seen),
            "{name}: models_seen"
        );
        assert_eq!(
            actual.reported_models,
            names(expected.reported_models),
            "{name}: reported_models"
        );
    }
}
