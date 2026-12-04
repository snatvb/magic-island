use std::collections::BTreeMap;

use chrono::{DateTime, LocalResult, NaiveDate, TimeDelta, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::pricing::{PriceTable, Speed, TokenUsage};
use crate::session::{Provider, Session};

pub const LEDGER_VERSION: u32 = 2;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LedgerRow {
    pub provider: Provider,
    pub model: String,
    pub speed: Speed,
    pub long_context: bool,
    pub tokens: TokenUsage,
    pub unreported: TokenUsage,
    pub reported_usd: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LedgerDay {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub rows: Vec<LedgerRow>,
    #[serde(default, skip_serializing_if = "kept_on_disk")]
    pub claude_absent: bool,
}

fn kept_on_disk(absent: &bool) -> bool {
    !*absent
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    version: u32,
    tiers: BTreeMap<String, u64>,
    filters: Vec<String>,
    days: BTreeMap<NaiveDate, LedgerDay>,
}

pub fn day_bounds<Tz: TimeZone>(date: NaiveDate, tz: &Tz) -> (DateTime<Utc>, DateTime<Utc>) {
    (local_midnight(tz, date), local_midnight(tz, next_day(date)))
}

pub fn summarize_day<'a>(
    sessions: impl Iterator<Item = &'a Session>,
    prices: &PriceTable,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> LedgerDay {
    let mut rows: BTreeMap<(Provider, String, Speed, bool), LedgerRow> = BTreeMap::new();
    for session in sessions {
        for answer in session.answers_between(start, end) {
            let long_context = prices.long_context(answer.model, answer.usage);
            let key = (
                answer.provider,
                answer.model.to_string(),
                answer.speed,
                long_context,
            );
            let row = rows.entry(key).or_insert_with(|| LedgerRow {
                provider: answer.provider,
                model: answer.model.to_string(),
                speed: answer.speed,
                long_context,
                tokens: TokenUsage::default(),
                unreported: TokenUsage::default(),
                reported_usd: 0.0,
            });
            row.tokens = sum_tokens(row.tokens, *answer.usage);
            match answer.reported {
                Some(reported) => row.reported_usd += reported,
                None => row.unreported = sum_tokens(row.unreported, *answer.usage),
            }
        }
    }
    LedgerDay {
        start,
        end,
        rows: rows.into_values().collect(),
        claude_absent: false,
    }
}

fn sum_tokens(left: TokenUsage, right: TokenUsage) -> TokenUsage {
    TokenUsage {
        input: left.input + right.input,
        output: left.output + right.output,
        cache_read: left.cache_read + right.cache_read,
        cache_write_5m: left.cache_write_5m + right.cache_write_5m,
        cache_write_1h: left.cache_write_1h + right.cache_write_1h,
    }
}

fn next_day(date: NaiveDate) -> NaiveDate {
    date.checked_add_signed(TimeDelta::days(1))
        .expect("date stays inside the chrono range")
}

fn local_midnight<Tz: TimeZone>(tz: &Tz, date: NaiveDate) -> DateTime<Utc> {
    let midnight = date
        .and_hms_opt(0, 0, 0)
        .expect("midnight always exists as a naive time");
    let mut shift = TimeDelta::zero();
    loop {
        match tz.from_local_datetime(&(midnight + shift)) {
            LocalResult::Single(local) | LocalResult::Ambiguous(local, _) => {
                return local.with_timezone(&Utc);
            }
            LocalResult::None => shift += TimeDelta::hours(1),
        }
    }
}

pub(crate) fn row_cost(prices: &PriceTable, row: &LedgerRow) -> f64 {
    prices.cost_of_row(
        &row.model,
        &row.tokens,
        &row.unreported,
        row.speed,
        row.long_context,
        row.reported_usd,
    )
}

impl Ledger {
    pub fn new(tiers: BTreeMap<String, u64>, filters: Vec<String>) -> Ledger {
        Ledger {
            version: LEDGER_VERSION,
            tiers,
            filters,
            days: BTreeMap::new(),
        }
    }

    pub fn fits(&self, tiers: &BTreeMap<String, u64>, filters: &[String]) -> bool {
        self.version == LEDGER_VERSION && self.tiers == *tiers && self.filters == *filters
    }

    pub fn emptied_for(&self, tiers: BTreeMap<String, u64>) -> Ledger {
        Ledger::new(tiers, self.filters.clone())
    }

    pub fn absorb(&mut self, newer: Ledger) {
        self.days.extend(newer.days);
    }

    pub fn insert(&mut self, date: NaiveDate, day: LedgerDay) {
        self.days.insert(date, day);
    }

    pub fn remove(&mut self, date: NaiveDate) {
        self.days.remove(&date);
    }

    pub fn stored_day<Tz: TimeZone>(&self, date: NaiveDate, tz: &Tz) -> Option<&LedgerDay> {
        let (start, end) = day_bounds(date, tz);
        self.days
            .get(&date)
            .filter(|day| day.start == start && day.end == end)
    }

    pub fn contains_day<Tz: TimeZone>(&self, date: NaiveDate, tz: &Tz) -> bool {
        self.stored_day(date, tz).is_some()
    }

    pub fn prune_before(&mut self, date: NaiveDate) {
        self.days.retain(|kept, _| *kept >= date);
    }

    pub fn drop_claude_absent(&mut self) -> bool {
        let kept = self.days.len();
        self.days.retain(|_, day| !day.claude_absent);
        self.days.len() != kept
    }

    pub fn len(&self) -> usize {
        self.days.len()
    }

    pub fn is_empty(&self) -> bool {
        self.days.is_empty()
    }

    pub fn missing<Tz: TimeZone>(&self, from: NaiveDate, to: NaiveDate, tz: &Tz) -> Vec<NaiveDate> {
        let mut missing = Vec::new();
        let mut date = from;
        while date < to {
            let (start, end) = day_bounds(date, tz);
            let stored = self.days.get(&date);
            if !stored.is_some_and(|day| day.start == start && day.end == end) {
                missing.push(date);
            }
            date = next_day(date);
        }
        missing
    }

    pub fn cost(&self, prices: &PriceTable, from: NaiveDate, to: NaiveDate) -> f64 {
        self.rows_between(from, to)
            .map(|row| row_cost(prices, row))
            .sum()
    }

    pub fn costs_by_model(
        &self,
        prices: &PriceTable,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<(String, f64)> {
        let mut totals: BTreeMap<String, f64> = BTreeMap::new();
        for row in self.rows_between(from, to) {
            *totals.entry(row.model.clone()).or_default() += row_cost(prices, row);
        }
        totals.into_iter().collect()
    }

    pub fn costs_by_provider(
        &self,
        prices: &PriceTable,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<(Provider, f64)> {
        let mut totals: BTreeMap<Provider, f64> = BTreeMap::new();
        for row in self.rows_between(from, to) {
            *totals.entry(row.provider).or_default() += row_cost(prices, row);
        }
        totals.into_iter().collect()
    }

    fn rows_between(&self, from: NaiveDate, to: NaiveDate) -> impl Iterator<Item = &LedgerRow> {
        self.days
            .iter()
            .filter(move |(date, _)| **date >= from && **date < to)
            .flat_map(|(_, day)| &day.rows)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a ledger always serializes")
    }

    pub fn from_json(json: &str) -> Result<Ledger, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[cfg(test)]
mod tests {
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

    fn days_of(
        prices: &PriceTable,
        sessions: &[Session],
        expected_first: f64,
        expected_second: f64,
    ) {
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
        let parsed =
            Ledger::from_json(&ledger.to_json()).expect("the flag survives the round trip");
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
}
