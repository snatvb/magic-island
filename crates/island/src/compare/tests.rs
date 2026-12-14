use super::*;
use crate::buckets::{BucketScope, usage_buckets};
use crate::usage::usage_report;
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use magic_island_domain::period::{UsagePeriod, day_bounds};
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_ledger::{Ledger, LedgerDay, LedgerRow, Memory};
use magic_island_pricing::{ModelPrice, PriceSettings, PriceTable, Speed, TokenUsage};

const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const HAIKU: &str = "claude-haiku-5-5";

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn tz(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

fn usage(input: u64, output: u64, cache_read: u64, write_5m: u64, write_1h: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m: write_5m,
        cache_write_1h: write_1h,
    }
}

fn row(model: &str, tokens: TokenUsage, long_context: bool, speed: Speed) -> LedgerRow {
    LedgerRow {
        provider: Provider::Claude,
        session: "s".to_string(),
        model: model.to_string(),
        speed,
        long_context,
        tokens,
        unreported: tokens,
        reported_usd: 0.0,
    }
}

fn reported_row(model: &str, tokens: TokenUsage, reported_usd: f64) -> LedgerRow {
    LedgerRow {
        unreported: TokenUsage::default(),
        reported_usd,
        ..row(model, tokens, false, Speed::Standard)
    }
}

fn compare_prices() -> PriceTable {
    fn entry(input: f64) -> String {
        format!(
            r#"{{"input":{input},"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0,"fast_multiplier":2.0}}"#
        )
    }
    PriceTable::from_json(&format!(
        r#"{{"models":{{"{OPUS}":{},"{SONNET}":{},"{HAIKU}":{}}},"families":{{"opus":"{OPUS}","sonnet":"{SONNET}","haiku":"{HAIKU}"}},"free":["<synthetic>"]}}"#,
        entry(4.0),
        entry(1.0),
        entry(0.25)
    ))
    .expect("valid price table")
}

fn query(period: UsagePeriod, model: Option<&str>, against: &[&str]) -> CompareQuery {
    CompareQuery {
        period,
        model: model.map(str::to_string),
        against: against.iter().map(|x| x.to_string()).collect(),
    }
}

fn day(rows: Vec<LedgerRow>) -> Buckets {
    vec![(utc("2026-12-01T00:00:00Z"), Some(rows))]
}

fn within(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

fn check(
    prices: &PriceTable,
    buckets: Buckets,
    query: &CompareQuery,
    expected_actual: Option<f64>,
    expected_models: Vec<(Option<f64>, Option<i64>)>,
) {
    let report = compare_report(buckets, prices, query, &[], &tz(0));
    assert_eq!(report.actual_usd, expected_actual, "actual");
    assert_eq!(report.models.len(), expected_models.len());
    for (model, (usd, diff)) in report.models.iter().zip(&expected_models) {
        assert_eq!(model.usd, *usd, "{} usd", model.model);
        assert_eq!(model.diff_percent, *diff, "{} diff", model.model);
    }
}

#[test]
fn compare_report_sums_actual_and_prices_each_model_as_x() {
    let prices = compare_prices();
    let week = UsagePeriod::Days7;

    check(
        &prices,
        day(vec![
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(2_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ]),
        &query(week, Some(OPUS), &[SONNET]),
        Some(4.0),
        vec![(Some(1.0), Some(-75))],
    );

    check(
        &prices,
        day(vec![row(
            OPUS,
            usage(1_000_000, 0, 0, 0, 0),
            false,
            Speed::Standard,
        )]),
        &query(week, None, &["no-such-model"]),
        Some(4.0),
        vec![(None, None)],
    );

    check(
        &prices,
        day(vec![row(
            OPUS,
            usage(1_000_000, 0, 0, 0, 0),
            false,
            Speed::Standard,
        )]),
        &query(week, None, &["<synthetic>"]),
        Some(4.0),
        vec![(Some(0.0), Some(-100))],
    );

    check(
        &prices,
        day(vec![row(
            SONNET,
            usage(0, 0, 0, 0, 0),
            false,
            Speed::Standard,
        )]),
        &query(week, None, &[HAIKU]),
        Some(0.0),
        vec![(Some(0.0), None)],
    );

    check(
        &prices,
        day(vec![row(
            OPUS,
            usage(1_000_000, 0, 0, 0, 0),
            false,
            Speed::Fast,
        )]),
        &query(week, None, &[OPUS]),
        Some(8.0),
        vec![(Some(8.0), Some(0))],
    );

    check(
        &prices,
        day(vec![reported_row(OPUS, usage(1_000_000, 0, 0, 0, 0), 9.0)]),
        &query(week, None, &[SONNET]),
        Some(9.0),
        vec![(Some(1.0), Some(-89))],
    );

    check(
        &prices,
        day(vec![reported_row(OPUS, usage(1_000_000, 0, 0, 0, 0), 6.0)]),
        &query(week, Some(OPUS), &[OPUS]),
        Some(6.0),
        vec![(Some(4.0), Some(-33))],
    );

    let mut tiered = compare_prices();
    tiered.set_price_settings(
        std::collections::BTreeMap::from([(
            "tiered".to_string(),
            ModelPrice {
                input: 1.0,
                long_context: Some(Box::new(magic_island_pricing::Tier {
                    above_prompt_tokens: 100_000,
                    price: ModelPrice {
                        input: 3.0,
                        ..ModelPrice::default()
                    },
                })),
                ..ModelPrice::default()
            }
            .into(),
        )])
        .into(),
    );
    check(
        &tiered,
        day(vec![row(
            OPUS,
            usage(1_000_000, 0, 0, 0, 0),
            true,
            Speed::Standard,
        )]),
        &query(week, None, &["tiered"]),
        Some(4.0),
        vec![(Some(3.0), Some(-25))],
    );
}

#[test]
fn the_report_is_built_for_the_chosen_model_or_the_top_cost_used_one() {
    let prices = compare_prices();
    let rows = [
        (None, "opus", 4.0),
        (Some("sonnet"), "sonnet", 2.0),
        (Some("no-such-model"), "opus", 4.0),
    ];
    for (chosen, expected, actual) in rows {
        let buckets = day(vec![
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(2_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ]);
        let report = compare_report(
            buckets,
            &prices,
            &query(UsagePeriod::Days7, chosen, &[]),
            &[],
            &tz(0),
        );
        assert_eq!(
            report.built_for.as_deref(),
            Some(expected),
            "chosen {chosen:?}"
        );
        assert_eq!(report.actual_usd, Some(actual), "chosen {chosen:?}");
    }
}

#[test]
fn an_unpriced_chosen_model_has_no_actual_and_no_diffs() {
    let prices = compare_prices();
    let report = compare_report(
        day(vec![row(
            "mystery",
            usage(1_000_000, 0, 0, 0, 0),
            false,
            Speed::Standard,
        )]),
        &prices,
        &query(UsagePeriod::Days7, Some("mystery"), &[SONNET]),
        &[],
        &tz(0),
    );
    assert_eq!(report.built_for.as_deref(), Some("mystery"));
    assert_eq!(report.actual_usd, None, "an unpriced model has no actual");
    assert!(
        report.cumulative.iter().all(|point| point.actual.is_none()),
        "the chart draws no Actual line"
    );
    assert_eq!(
        report.cumulative[0].models,
        vec![Some(1.0)],
        "the model amount stays"
    );
    assert_eq!(report.models[0].usd, Some(1.0));
    assert_eq!(
        report.models[0].diff_percent, None,
        "there is nothing to compare against"
    );
}

#[test]
fn used_and_used_recently_are_ordered_by_cost_desc_then_id() {
    let prices = compare_prices();
    let buckets = day(vec![
        row(HAIKU, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
    ]);
    let report = compare_report(
        day(vec![
            row(HAIKU, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ]),
        &prices,
        &query(UsagePeriod::Days7, None, &[]),
        &[],
        &tz(0),
    );
    let used: Vec<&str> = report.used.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(used, ["opus", "sonnet", "haiku"]);
    assert_eq!(
        used_recently(&buckets, &prices),
        ["opus", "sonnet", "haiku"]
    );
}

#[test]
fn cumulative_runs_and_stops_at_a_loading_bucket() {
    let prices = compare_prices();
    let buckets: Buckets = vec![
        (
            utc("2026-12-01T00:00:00Z"),
            Some(vec![row(
                OPUS,
                usage(1_000_000, 0, 0, 0, 0),
                false,
                Speed::Standard,
            )]),
        ),
        (
            utc("2026-12-02T00:00:00Z"),
            Some(vec![row(
                OPUS,
                usage(1_000_000, 0, 0, 0, 0),
                false,
                Speed::Standard,
            )]),
        ),
        (utc("2026-12-03T00:00:00Z"), None),
    ];
    let report = compare_report(
        buckets,
        &prices,
        &query(UsagePeriod::Days7, None, &[SONNET]),
        &[],
        &tz(0),
    );
    assert!(!report.complete);
    assert_eq!(report.cumulative[0].actual, Some(4.0));
    assert_eq!(report.cumulative[1].actual, Some(8.0));
    assert_eq!(report.cumulative[2].actual, None);
    assert_eq!(report.cumulative[0].models, vec![Some(1.0)]);
    assert_eq!(report.cumulative[1].models, vec![Some(2.0)]);
    assert_eq!(report.cumulative[2].models, vec![None]);
}

fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
}

fn holding(since: &str, whole: bool) -> Memory {
    Memory {
        since: utc(since),
        whole,
    }
}

fn opus_session(at: &str) -> Session {
    let mut session = Session::new(Provider::Claude, "s".to_string());
    let mut script = Script::default();
    session.apply_events(script.events(
        &Lane::Main,
        Step::Reply(Reply {
            at: utc(at),
            key: "m1".to_string(),
            model: OPUS.to_string(),
            closes: false,
            usage: usage(1_000_000, 0, 0, 0, 0),
            speed: Speed::Standard,
        }),
    ));
    session
}

fn stored_ledger(prices: &PriceTable, date: NaiveDate, rows: Vec<LedgerRow>) -> Ledger {
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    let (start, end) = day_bounds(date, &tz(0));
    ledger.insert(
        date,
        LedgerDay {
            rows,
            ..LedgerDay::empty(start, end)
        },
    );
    ledger
}

#[test]
fn actual_equals_usage_report_across_periods() {
    let prices = compare_prices();
    let now = utc("2026-12-02T12:00:00Z");
    let memory = holding("2026-11-30T00:00:00Z", true);
    let ledger = stored_ledger(
        &prices,
        naive(2026, 12, 1),
        vec![
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(2_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ],
    );
    let scope = BucketScope {
        sessions: Vec::new(),
        ledger: &ledger,
        prices: &prices,
        memory,
        now,
        tz: &tz(0),
    };
    for period in [UsagePeriod::Days7, UsagePeriod::Days30] {
        let usage = usage_report(
            std::iter::empty(),
            &ledger,
            &prices,
            memory,
            period,
            now,
            &tz(0),
        );
        let all = compare_report(
            usage_buckets(&scope, period),
            &prices,
            &query(period, None, &[]),
            &[],
            &tz(0),
        );
        assert_eq!(all.built_for.as_deref(), Some("opus"), "{period:?}");
        let opus_usage: f64 = usage
            .models
            .iter()
            .filter(|share| share.label == "opus")
            .map(|share| share.usd)
            .sum();
        let actual = all.actual_usd.expect("a priced model has an actual");
        assert!(
            within(actual, opus_usage),
            "{period:?}: {actual} vs {opus_usage}"
        );
        assert_eq!(all.complete, usage.complete, "{period:?} complete");
        let opus = compare_report(
            usage_buckets(&scope, period),
            &prices,
            &query(period, Some("opus"), &[]),
            &[],
            &tz(0),
        );
        let opus_usage: f64 = usage
            .models
            .iter()
            .filter(|share| share.label == "opus")
            .map(|share| share.usd)
            .sum();
        let actual = opus.actual_usd.expect("a priced model has an actual");
        assert!(
            within(actual, opus_usage),
            "{period:?}: {actual} vs {opus_usage}"
        );
    }

    let session = opus_session("2026-12-02T11:00:00Z");
    let sessions: Vec<&Session> = vec![&session];
    let empty = Ledger::new(prices.tiers(), Vec::new());
    let usage = usage_report(
        sessions.iter().copied(),
        &empty,
        &prices,
        memory,
        UsagePeriod::Hours24,
        now,
        &tz(0),
    );
    let hour_scope = BucketScope {
        sessions,
        ledger: &empty,
        prices: &prices,
        memory,
        now,
        tz: &tz(0),
    };
    let all = compare_report(
        usage_buckets(&hour_scope, UsagePeriod::Hours24),
        &prices,
        &query(UsagePeriod::Hours24, None, &[]),
        &[],
        &tz(0),
    );
    assert_eq!(all.built_for.as_deref(), Some("opus"));
    let actual = all.actual_usd.expect("a priced model has an actual");
    assert!(
        within(actual, usage.usd),
        "Hours24: {actual} vs {}",
        usage.usd
    );
}

#[test]
fn group_members_share_one_used_row() {
    let mut prices = compare_prices();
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
            vec![OPUS.to_string(), SONNET.to_string()],
        )]),
    });
    let report = compare_report(
        day(vec![
            row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
        ]),
        &prices,
        &query(UsagePeriod::Days7, None, &[]),
        &[],
        &tz(0),
    );
    let used: Vec<(&str, f64)> = report
        .used
        .iter()
        .map(|(id, usd)| (id.as_str(), *usd))
        .collect();
    assert_eq!(used, vec![("local", 2.0)], "{used:?}");
    assert_eq!(
        used_recently(
            &day(vec![
                row(OPUS, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
                row(SONNET, usage(1_000_000, 0, 0, 0, 0), false, Speed::Standard),
            ]),
            &prices
        ),
        vec!["local".to_string()]
    );
}

#[test]
fn a_group_name_in_compare_counts_its_variants() {
    let mut prices = compare_prices();
    prices.set_price_settings(PriceSettings {
        groups: std::collections::BTreeMap::from([(
            "local".to_string(),
            vec![OPUS.to_string(), SONNET.to_string()],
        )]),
        ..Default::default()
    });
    let report = compare_report(
        day(vec![row(
            OPUS,
            usage(1_000_000, 0, 0, 0, 0),
            false,
            Speed::Standard,
        )]),
        &prices,
        &query(UsagePeriod::Days7, None, &["local"]),
        &[],
        &tz(0),
    );
    assert_eq!(report.models[0].variants, 2);
}
