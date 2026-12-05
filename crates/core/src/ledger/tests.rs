use super::*;
use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use crate::opencode::OpenCodeAnswer;
use crate::pricing::{ModelPrice, Tier};
use crate::session::Stream;
use chrono::{FixedOffset, NaiveDateTime};

const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const HAIKU: &str = "claude-haiku-5-5";
const QWEN: &str = "gateway/qwen3.8-flash-next";

const LEDGER_JSON: &str = concat!(
    r#"{"version":2,"tiers":{"claude-haiku-5-5":100000},"filters":["proj-a"],"days":{"#,
    r#""2026-11-30":{"start":"2026-11-30T00:00:00Z","end":"2026-12-01T00:00:00Z","rows":["#,
    r#"{"provider":"claude","model":"claude-opus-5-5","speed":"standard","long_context":false,"#,
    r#""tokens":{"input":1000000,"output":10000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""unreported":{"input":1000000,"output":10000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""reported_usd":0.0},"#,
    r#"{"provider":"claude","model":"claude-haiku-5-5","speed":"standard","long_context":true,"#,
    r#""tokens":{"input":120000,"output":1000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""unreported":{"input":120000,"output":1000,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""reported_usd":0.0}]},"#,
    r#""2026-12-01":{"start":"2026-12-01T00:00:00Z","end":"2026-12-02T00:00:00Z","rows":["#,
    r#"{"provider":"opencode","model":"gateway/qwen3.8-flash-next","speed":"fast","long_context":false,"#,
    r#""tokens":{"input":3000,"output":900,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""unreported":{"input":0,"output":0,"cache_read":0,"cache_write_5m":0,"cache_write_1h":0},"#,
    r#""reported_usd":0.03}]}}}"#,
);

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
}

fn offset(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

fn tz(hours: i32) -> FixedOffset {
    offset(hours)
}

#[derive(Clone, Copy)]
struct Seasonal {
    transition: NaiveDateTime,
    before: i32,
    after: i32,
}

impl Seasonal {
    fn new(transition: &str, before: i32, after: i32) -> Seasonal {
        Seasonal {
            transition: NaiveDateTime::parse_from_str(transition, "%Y-%m-%dT%H:%M:%S")
                .expect("valid transition"),
            before,
            after,
        }
    }

    fn offset_at_utc(&self, utc: &NaiveDateTime) -> FixedOffset {
        let hours = if *utc < self.transition {
            self.before
        } else {
            self.after
        };
        offset(hours)
    }
}

impl TimeZone for Seasonal {
    type Offset = FixedOffset;

    fn from_offset(_offset: &FixedOffset) -> Seasonal {
        panic!("the test timezone is never built from an offset")
    }

    fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<FixedOffset> {
        self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).expect("midnight exists"))
    }

    fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
        let mut valid: Vec<FixedOffset> = Vec::new();
        for hours in [self.before, self.after] {
            let candidate = *local - TimeDelta::hours(i64::from(hours));
            let wanted = offset(hours);
            if self.offset_at_utc(&candidate) == wanted && !valid.contains(&wanted) {
                valid.push(wanted);
            }
        }
        match valid.len() {
            0 => LocalResult::None,
            1 => LocalResult::Single(valid[0]),
            _ => LocalResult::Ambiguous(valid[0], valid[1]),
        }
    }

    fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
        self.offset_at_utc(&utc.and_hms_opt(0, 0, 0).expect("midnight exists"))
    }

    fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
        self.offset_at_utc(utc)
    }
}

fn usage(input: u64, output: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read: 0,
        cache_write_5m: 0,
        cache_write_1h: 0,
    }
}

fn claude(
    session: &mut Session,
    at: DateTime<Utc>,
    message_id: &str,
    model: &str,
    speed: Speed,
    tokens: TokenUsage,
) {
    session.apply(
        &Stream::Main,
        ClaudeLine {
            cwd: None,
            record: ClaudeRecord::Assistant(AssistantMessage {
                at,
                message_id: message_id.to_string(),
                request_id: Some("req_1".to_string()),
                model: model.to_string(),
                stop_reason: None,
                usage: tokens,
                speed,
            }),
        },
    );
}

fn opencode(
    session: &mut Session,
    at: DateTime<Utc>,
    message_id: &str,
    model: &str,
    tokens: TokenUsage,
    reported: f64,
) {
    session.apply_opencode(&OpenCodeAnswer {
        session_id: session.id().to_string(),
        message_id: message_id.to_string(),
        at,
        completed: None,
        model: model.to_string(),
        usage: tokens,
        reported_cost: reported,
    });
}

fn sessions() -> Vec<Session> {
    let mut claude_session = Session::new(Provider::Claude, "s1".to_string());
    claude(
        &mut claude_session,
        utc("2026-11-30T00:00:00Z"),
        "msg_6",
        OPUS,
        Speed::Standard,
        usage(500_000, 0),
    );
    claude(
        &mut claude_session,
        utc("2026-11-30T10:00:00Z"),
        "msg_1",
        OPUS,
        Speed::Standard,
        usage(1_000_000, 10_000),
    );
    claude(
        &mut claude_session,
        utc("2026-11-30T11:00:00Z"),
        "msg_2",
        OPUS,
        Speed::Fast,
        usage(0, 100_000),
    );
    claude(
        &mut claude_session,
        utc("2026-11-30T12:00:00Z"),
        "msg_3",
        HAIKU,
        Speed::Standard,
        usage(120_000, 1_000),
    );
    claude(
        &mut claude_session,
        utc("2026-12-01T09:00:00Z"),
        "msg_4",
        HAIKU,
        Speed::Standard,
        usage(50_000, 2_000),
    );
    claude(
        &mut claude_session,
        utc("2026-12-01T10:00:00Z"),
        "msg_5",
        SONNET,
        Speed::Standard,
        usage(0, 5),
    );
    claude(
        &mut claude_session,
        utc("2026-12-01T10:00:01Z"),
        "msg_5",
        SONNET,
        Speed::Standard,
        usage(0, 9),
    );
    let mut opencode_session = Session::new(Provider::OpenCode, "oc1".to_string());
    opencode(
        &mut opencode_session,
        utc("2026-11-30T13:00:00Z"),
        "omsg_1",
        QWEN,
        usage(1_000, 500),
        0.0123,
    );
    opencode(
        &mut opencode_session,
        utc("2026-11-30T13:30:00Z"),
        "omsg_2",
        QWEN,
        usage(2_000, 700),
        0.0,
    );
    opencode(
        &mut opencode_session,
        utc("2026-12-01T09:30:00Z"),
        "omsg_3",
        SONNET,
        usage(3_000, 400),
        0.02,
    );
    opencode(
        &mut opencode_session,
        utc("2026-12-01T00:00:00Z"),
        "omsg_4",
        QWEN,
        usage(100, 100),
        0.05,
    );
    vec![claude_session, opencode_session]
}

fn ledger_for(prices: &PriceTable, sessions: &[Session]) -> Ledger {
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    for date in [naive(2026, 11, 30), naive(2026, 12, 1)] {
        let (start, end) = day_bounds(date, &tz(0));
        let day = summarize_day(sessions.iter(), prices, start, end);
        ledger.insert(date, day);
    }
    ledger
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
}

fn days_of(prices: &PriceTable, sessions: &[Session], expected_first: f64, expected_second: f64) {
    for (date, expected) in [
        (naive(2026, 11, 30), expected_first),
        (naive(2026, 12, 1), expected_second),
    ] {
        let (start, end) = day_bounds(date, &tz(0));
        let sessions_cost: f64 = sessions
            .iter()
            .map(|session| session.cost_between(prices, start, end))
            .sum();
        assert!(
            within(sessions_cost, expected),
            "day {date}: sessions {sessions_cost} vs {expected}"
        );
        let day = summarize_day(sessions.iter(), prices, start, end);
        let mut ledger = Ledger::new(prices.tiers(), Vec::new());
        ledger.insert(date, day);
        let cost = ledger.cost(prices, date, next_day(date));
        assert!(
            within(cost, sessions_cost),
            "day {date}: ledger {cost} vs sessions {sessions_cost}"
        );
    }
}

#[test]
fn ledger_cost_matches_the_session_costs_day_by_day() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    days_of(&prices, &sessions, 10.274_8, 0.076_09);
}

#[test]
fn ledger_cost_with_an_own_price_matches_the_session_costs() {
    let mut prices = PriceTable::embedded();
    prices.set_overrides(BTreeMap::from([(
        QWEN.to_string(),
        ModelPrice {
            input: 1.0,
            output: 2.0,
            ..ModelPrice::default()
        },
    )]));
    days_of(&prices, &sessions(), 10.267_9, 0.026_39);
}

#[test]
fn model_and_provider_sums_add_up_to_the_ledger_cost() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let ledger = ledger_for(&prices, &sessions);
    let (from, to) = (naive(2026, 11, 30), naive(2026, 12, 2));
    let total = ledger.cost(&prices, from, to);
    let by_model = ledger.costs_by_model(&prices, from, to);
    let by_provider = ledger.costs_by_provider(&prices, from, to);
    let model_sum: f64 = by_model.iter().map(|(_, usd)| usd).sum();
    let provider_sum: f64 = by_provider.iter().map(|(_, usd)| usd).sum();
    assert!(within(model_sum, total), "{model_sum} vs {total}");
    assert!(within(provider_sum, total), "{provider_sum} vs {total}");
    assert!(total > 0.0);
    let models: Vec<&str> = by_model.iter().map(|(model, _)| model.as_str()).collect();
    assert_eq!(models, vec![HAIKU, OPUS, SONNET, QWEN]);
    let providers: Vec<Provider> = by_provider.iter().map(|(provider, _)| *provider).collect();
    assert_eq!(providers, vec![Provider::Claude, Provider::OpenCode]);
}

#[test]
fn summarize_day_groups_answers_into_rows() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let (start, end) = day_bounds(naive(2026, 11, 30), &tz(0));
    let day = summarize_day(sessions.iter(), &prices, start, end);
    assert_eq!(day.start, start);
    assert_eq!(day.end, end);
    let keys: Vec<(Provider, &str, Speed, bool)> = day
        .rows
        .iter()
        .map(|row| {
            (
                row.provider,
                row.model.as_str(),
                row.speed,
                row.long_context,
            )
        })
        .collect();
    assert_eq!(
        keys,
        vec![
            (Provider::Claude, HAIKU, Speed::Standard, true),
            (Provider::Claude, OPUS, Speed::Standard, false),
            (Provider::Claude, OPUS, Speed::Fast, false),
            (Provider::OpenCode, QWEN, Speed::Standard, false),
        ]
    );
    assert_eq!(day.rows[0].tokens, usage(120_000, 1_000));
    assert_eq!(day.rows[0].unreported, usage(120_000, 1_000));
    assert_eq!(day.rows[3].tokens, usage(3_000, 1_200));
    assert_eq!(day.rows[3].unreported, usage(2_000, 700));
    assert!(within(day.rows[3].reported_usd, 0.0123));
}

#[test]
fn day_bounds_uses_the_local_midnights_of_the_day() {
    let (start, end) = day_bounds(naive(2026, 11, 30), &tz(3));
    assert_eq!(start, utc("2026-11-29T21:00:00Z"));
    assert_eq!(end, utc("2026-11-30T21:00:00Z"));
}

#[test]
fn day_bounds_shortens_the_spring_forward_day() {
    let seasonal = Seasonal::new("2026-03-28T22:00:00", 2, 3);
    let (start, end) = day_bounds(naive(2026, 3, 29), &seasonal);
    assert_eq!(start, utc("2026-03-28T22:00:00Z"));
    assert_eq!(end, utc("2026-03-29T21:00:00Z"));
    assert_eq!(
        (end - start).num_hours(),
        23,
        "the spring-forward day is 23 hours"
    );
}

#[test]
fn day_bounds_lengthens_the_autumn_back_day() {
    let seasonal = Seasonal::new("2026-10-24T22:00:00", 3, 2);
    let (start, end) = day_bounds(naive(2026, 10, 25), &seasonal);
    assert_eq!(start, utc("2026-10-24T21:00:00Z"));
    assert_eq!(end, utc("2026-10-25T22:00:00Z"));
    assert_eq!(
        (end - start).num_hours(),
        25,
        "the autumn back day is 25 hours"
    );
}

#[test]
fn missing_is_empty_when_every_day_is_present_with_matching_bounds() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let ledger = ledger_for(&prices, &sessions);
    assert!(
        ledger
            .missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(0))
            .is_empty()
    );
}

#[test]
fn missing_lists_absent_days_and_days_with_other_bounds() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let mut ledger = ledger_for(&prices, &sessions);
    ledger.days.remove(&naive(2026, 12, 1));
    assert_eq!(
        ledger.missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(0)),
        vec![naive(2026, 12, 1)]
    );
    assert_eq!(
        ledger.missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(3)),
        vec![naive(2026, 11, 30), naive(2026, 12, 1)]
    );
    let empty = Ledger::new(prices.tiers(), Vec::new());
    assert_eq!(
        empty.missing(naive(2026, 11, 28), naive(2026, 12, 1), &tz(0)),
        vec![
            naive(2026, 11, 28),
            naive(2026, 11, 29),
            naive(2026, 11, 30)
        ]
    );
}

#[test]
fn contains_day_and_stored_day_follow_the_zone_bounds_after_a_zone_move() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let ledger = ledger_for(&prices, &sessions);
    let date = naive(2026, 11, 30);
    assert!(ledger.contains_day(date, &tz(0)));
    assert!(ledger.stored_day(date, &tz(0)).is_some());
    assert!(!ledger.contains_day(date, &tz(3)));
    assert!(ledger.stored_day(date, &tz(3)).is_none());
}

#[test]
fn fits_requires_the_same_version_tiers_and_filters() {
    let prices = PriceTable::embedded();
    let tiers = prices.tiers();
    let filters = vec!["proj-a".to_string()];
    let mut ledger = Ledger::new(tiers.clone(), filters.clone());
    assert!(ledger.fits(&tiers, &filters));
    assert!(!ledger.fits(&BTreeMap::new(), &filters));
    assert!(!ledger.fits(&BTreeMap::from([(HAIKU.to_string(), 200_000)]), &filters));
    assert!(!ledger.fits(&tiers, &Vec::new()));
    assert!(!ledger.fits(&tiers, &["proj-b".to_string()]));
    ledger.version += 1;
    assert!(!ledger.fits(&tiers, &filters));
}

#[test]
fn a_user_tier_joins_the_tier_map_and_stops_an_older_ledger_from_fitting() {
    let mut prices = PriceTable::embedded();
    let base = ModelPrice {
        input: 1.0,
        output: 2.0,
        ..ModelPrice::default()
    };
    prices.set_overrides(BTreeMap::from([(QWEN.to_string(), base.clone())]));
    let ledger = Ledger::new(prices.tiers(), Vec::new());
    assert!(ledger.fits(&prices.tiers(), &Vec::new()));
    let tiered = ModelPrice {
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 200_000,
            price: base,
        })),
        ..ModelPrice::default()
    };
    prices.set_overrides(BTreeMap::from([(QWEN.to_string(), tiered)]));
    assert_eq!(prices.tiers().get(QWEN), Some(&200_000));
    assert!(
        !ledger.fits(&prices.tiers(), &Vec::new()),
        "a day summarised before the tier exists must be rebuilt"
    );
}

#[test]
fn a_ledger_saved_under_the_old_filtered_meaning_does_not_fit() {
    let prices = PriceTable::embedded();
    let saved = json_ledger()
        .to_json()
        .replace("\"version\":2", "\"version\":1");
    let old = Ledger::from_json(&saved).expect("the old json still parses");
    assert!(!old.fits(&prices.tiers(), &["proj-a".to_string()]));
}

#[test]
fn json_round_trip_preserves_the_ledger() {
    let ledger = json_ledger();
    let text = ledger.to_json();
    assert_eq!(text, LEDGER_JSON);
    let parsed = Ledger::from_json(&text).expect("the ledger json parses back");
    assert_eq!(parsed, ledger);
}

#[test]
fn json_rejects_garbage() {
    assert!(Ledger::from_json("{").is_err());
    assert!(Ledger::from_json(r#"{"version":1}"#).is_err());
}

#[test]
fn prune_before_drops_the_older_days() {
    let mut ledger = json_ledger();
    ledger.insert(
        naive(2026, 11, 29),
        LedgerDay {
            start: utc("2026-11-29T00:00:00Z"),
            end: utc("2026-11-30T00:00:00Z"),
            rows: Vec::new(),
            claude_absent: false,
        },
    );
    ledger.prune_before(naive(2026, 11, 30));
    assert!(
        ledger
            .missing(naive(2026, 11, 30), naive(2026, 12, 2), &tz(0))
            .is_empty()
    );
    assert!(!ledger.days.contains_key(&naive(2026, 11, 29)));
    ledger.prune_before(naive(2026, 12, 1));
    assert_eq!(
        ledger.days.keys().copied().collect::<Vec<NaiveDate>>(),
        vec![naive(2026, 12, 1)]
    );
}

#[test]
fn tiers_lists_the_built_in_long_context_thresholds() {
    let prices = PriceTable::embedded();
    assert_eq!(
        prices.tiers(),
        BTreeMap::from([(HAIKU.to_string(), 100_000)])
    );
    assert!(prices.long_context(HAIKU, &usage(120_000, 0)));
    assert!(!prices.long_context(HAIKU, &usage(100_000, 0)));
    assert!(!prices.long_context(OPUS, &usage(10_000_000, 0)));
}

fn json_ledger() -> Ledger {
    let mut ledger = Ledger::new(
        BTreeMap::from([(HAIKU.to_string(), 100_000)]),
        vec!["proj-a".to_string()],
    );
    ledger.insert(
        naive(2026, 11, 30),
        LedgerDay {
            start: utc("2026-11-30T00:00:00Z"),
            end: utc("2026-12-01T00:00:00Z"),
            rows: vec![
                LedgerRow {
                    provider: Provider::Claude,
                    model: OPUS.to_string(),
                    speed: Speed::Standard,
                    long_context: false,
                    tokens: usage(1_000_000, 10_000),
                    unreported: usage(1_000_000, 10_000),
                    reported_usd: 0.0,
                },
                LedgerRow {
                    provider: Provider::Claude,
                    model: HAIKU.to_string(),
                    speed: Speed::Standard,
                    long_context: true,
                    tokens: usage(120_000, 1_000),
                    unreported: usage(120_000, 1_000),
                    reported_usd: 0.0,
                },
            ],
            claude_absent: false,
        },
    );
    ledger.insert(
        naive(2026, 12, 1),
        LedgerDay {
            start: utc("2026-12-01T00:00:00Z"),
            end: utc("2026-12-02T00:00:00Z"),
            rows: vec![LedgerRow {
                provider: Provider::OpenCode,
                model: QWEN.to_string(),
                speed: Speed::Fast,
                long_context: false,
                tokens: usage(3_000, 900),
                unreported: TokenUsage::default(),
                reported_usd: 0.03,
            }],
            claude_absent: false,
        },
    );
    ledger
}

fn absent_day() -> LedgerDay {
    let (start, end) = day_bounds(naive(2026, 12, 2), &tz(0));
    LedgerDay {
        start,
        end,
        rows: Vec::new(),
        claude_absent: true,
    }
}

#[test]
fn drop_claude_absent_leaves_real_days_and_reports_whether_anything_left() {
    let mut ledger = json_ledger();
    assert!(!ledger.drop_claude_absent());
    ledger.insert(naive(2026, 12, 2), absent_day());
    assert!(
        ledger
            .missing(naive(2026, 12, 2), naive(2026, 12, 3), &tz(0))
            .is_empty()
    );
    assert!(ledger.drop_claude_absent());
    assert!(ledger.stored_day(naive(2026, 12, 2), &tz(0)).is_none());
    assert!(ledger.stored_day(naive(2026, 11, 30), &tz(0)).is_some());
    assert!(ledger.stored_day(naive(2026, 12, 1), &tz(0)).is_some());
}

#[test]
fn an_absent_day_survives_the_saved_json_and_an_unmarked_day_needs_no_flag() {
    let mut ledger = json_ledger();
    ledger.insert(naive(2026, 12, 2), absent_day());
    let parsed = Ledger::from_json(&ledger.to_json()).expect("the flag survives the round trip");
    assert_eq!(parsed, ledger);
    let legacy = Ledger::from_json(LEDGER_JSON).expect("json without the flag still parses");
    assert!(
        !legacy
            .stored_day(naive(2026, 11, 30), &tz(0))
            .expect("the day")
            .claude_absent
    );
    assert_eq!(legacy, json_ledger());
}

#[test]
fn day_totals_added_in_two_calls_equal_summarize_day_over_both_sessions() {
    let prices = PriceTable::embedded();
    let sessions = sessions();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-02T00:00:00Z"));
    let mut totals = DayTotals::new(start, end);
    totals.add(sessions[..1].iter(), &prices);
    totals.add(sessions[1..].iter(), &prices);
    assert_eq!(
        totals.finish(),
        summarize_day(sessions.iter(), &prices, start, end)
    );
}

#[test]
fn answers_split_into_rows_by_speed_and_long_context() {
    let cases = [
        (
            "same speed and context",
            Speed::Standard,
            Speed::Standard,
            50_000,
            50_000,
            1,
        ),
        (
            "speed differs",
            Speed::Standard,
            Speed::Fast,
            50_000,
            50_000,
            2,
        ),
        (
            "long context differs",
            Speed::Standard,
            Speed::Standard,
            50_000,
            120_000,
            2,
        ),
    ];
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    for (name, first_speed, second_speed, first_input, second_input, expected_rows) in cases {
        let mut session = Session::new(Provider::Claude, "s1".to_string());
        claude(
            &mut session,
            utc("2026-11-30T10:00:00Z"),
            "msg_a",
            HAIKU,
            first_speed,
            usage(first_input, 0),
        );
        claude(
            &mut session,
            utc("2026-11-30T11:00:00Z"),
            "msg_b",
            HAIKU,
            second_speed,
            usage(second_input, 0),
        );
        let mut totals = DayTotals::new(start, end);
        totals.add(std::iter::once(&session), &prices);
        let day = totals.finish();
        assert_eq!(day.rows.len(), expected_rows, "{name}");
        let input: u64 = day.rows.iter().map(|row| row.tokens.input).sum();
        assert_eq!(input, first_input + second_input, "{name}");
    }
}

#[test]
fn an_answer_at_the_day_start_counts_and_one_at_the_day_end_does_not() {
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    let mut session = Session::new(Provider::Claude, "s1".to_string());
    claude(
        &mut session,
        start,
        "msg_start",
        HAIKU,
        Speed::Standard,
        usage(7, 0),
    );
    claude(
        &mut session,
        end,
        "msg_end",
        HAIKU,
        Speed::Standard,
        usage(1_000, 0),
    );
    let mut totals = DayTotals::new(start, end);
    totals.add(std::iter::once(&session), &prices);
    let day = totals.finish();
    assert_eq!(day.rows.len(), 1);
    assert_eq!(day.rows[0].tokens, usage(7, 0));
}

#[test]
fn a_day_without_answers_has_no_rows() {
    let prices = PriceTable::embedded();
    let (start, end) = (utc("2026-11-30T00:00:00Z"), utc("2026-12-01T00:00:00Z"));
    let mut later = Session::new(Provider::Claude, "s1".to_string());
    claude(
        &mut later,
        utc("2026-12-02T00:00:00Z"),
        "msg_late",
        HAIKU,
        Speed::Standard,
        usage(1, 0),
    );
    let cases: [Vec<Session>; 2] = [Vec::new(), vec![later]];
    for case in cases {
        let mut totals = DayTotals::new(start, end);
        totals.add(case.iter(), &prices);
        assert!(totals.finish().rows.is_empty());
    }
}
