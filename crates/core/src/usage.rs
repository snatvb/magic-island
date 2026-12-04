use std::collections::BTreeMap;

use chrono::{DateTime, LocalResult, NaiveDateTime, TimeDelta, TimeZone, Timelike, Utc};

use crate::island::{LEDGER_MONTH_DAYS, Memory, add_days, day_rows};
use crate::ledger::{Ledger, LedgerRow, day_bounds, row_cost, summarize_day};
use crate::pricing::{PriceLookup, PriceSource, PriceTable, TokenUsage};
use crate::session::{Provider, Session};

const HOURS: i64 = 24;
const WEEK_DAYS: i64 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsagePeriod {
    Hours24,
    Days7,
    Days30,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderUsage {
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsagePoint {
    pub start: DateTime<Utc>,
    pub start_local: NaiveDateTime,
    pub providers: Option<Vec<ProviderUsage>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TokenTotals {
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CostByType {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
    pub agent_reported: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProviderShare {
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
    pub share_percent: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ModelShare {
    pub label: String,
    pub provider: Provider,
    pub usd: f64,
    pub processed_tokens: u64,
    pub share_percent: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeShare {
    pub start: DateTime<Utc>,
    pub start_local: NaiveDateTime,
    pub usd: f64,
    pub processed_tokens: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UsageReport {
    pub period: UsagePeriod,
    pub points: Vec<UsagePoint>,
    pub complete: bool,
    pub recounting: bool,
    pub usd: f64,
    pub processed_tokens: u64,
    pub providers: Vec<ProviderShare>,
    pub tokens: TokenTotals,
    pub cost_by_type: CostByType,
    pub cache_savings_usd: f64,
    pub models: Vec<ModelShare>,
    pub breakdown: Vec<TimeShare>,
}

#[derive(Default)]
struct Totals {
    usd: f64,
    processed_tokens: u64,
    tokens: TokenTotals,
    cost: CostByType,
    cache_savings_usd: f64,
    providers: BTreeMap<Provider, (f64, u64)>,
    models: BTreeMap<(Provider, String), (f64, u64)>,
}

impl Totals {
    fn add_rows(&mut self, prices: &PriceTable, rows: &[LedgerRow], costs: &[f64]) {
        for (row, &usd) in rows.iter().zip(costs) {
            let tokens = row.tokens.processed_tokens();
            self.usd += usd;
            self.processed_tokens += tokens;
            self.tokens.input += row.tokens.input;
            self.tokens.output += row.tokens.output;
            self.tokens.cache_write += row.tokens.cache_write_5m + row.tokens.cache_write_1h;
            self.tokens.cache_read += row.tokens.cache_read;
            let overridden = matches!(
                prices.lookup(&row.model, &TokenUsage::default()),
                PriceLookup::Priced {
                    source: PriceSource::Override,
                    ..
                }
            );
            let priced = if overridden {
                &row.tokens
            } else {
                &row.unreported
            };
            self.add_cost(prices, row, overridden, priced);
            self.cache_savings_usd += cache_savings_usd(prices, row, overridden);
            let provider = self.providers.entry(row.provider).or_default();
            provider.0 += usd;
            provider.1 += tokens;
            let model = self
                .models
                .entry((row.provider, row.model.clone()))
                .or_default();
            model.0 += usd;
            model.1 += tokens;
        }
    }

    fn add_cost(
        &mut self,
        prices: &PriceTable,
        row: &LedgerRow,
        overridden: bool,
        priced: &TokenUsage,
    ) {
        if !overridden {
            self.cost.agent_reported += row.reported_usd;
        }
        let costs = piece_costs(prices, row, overridden, priced);
        self.cost.input += costs[0];
        self.cost.output += costs[1];
        self.cost.cache_write += costs[2];
        self.cost.cache_read += costs[3];
    }
}

fn cache_savings_usd(prices: &PriceTable, row: &LedgerRow, overridden: bool) -> f64 {
    if row.tokens.cache_read == 0 {
        return 0.0;
    }
    let at_rate = |as_input: bool| TokenUsage {
        input: if as_input { row.tokens.cache_read } else { 0 },
        cache_read: if as_input { 0 } else { row.tokens.cache_read },
        ..TokenUsage::default()
    };
    let value = |usage: TokenUsage| {
        if overridden {
            prices
                .cost_usd(&row.model, &usage, row.speed)
                .unwrap_or_default()
        } else {
            prices
                .cost_of_tokens(&row.model, &usage, row.speed, row.long_context)
                .unwrap_or_default()
        }
    };
    value(at_rate(true)) - value(at_rate(false))
}

fn piece_costs(
    prices: &PriceTable,
    row: &LedgerRow,
    overridden: bool,
    priced: &TokenUsage,
) -> [f64; 4] {
    let single = |piece: TokenUsage| {
        if overridden {
            prices
                .cost_usd(&row.model, &piece, row.speed)
                .unwrap_or_default()
        } else {
            prices
                .cost_of_tokens(&row.model, &piece, row.speed, row.long_context)
                .unwrap_or_default()
        }
    };
    [
        single(TokenUsage {
            input: priced.input,
            ..TokenUsage::default()
        }),
        single(TokenUsage {
            output: priced.output,
            ..TokenUsage::default()
        }),
        single(TokenUsage {
            cache_write_5m: priced.cache_write_5m,
            cache_write_1h: priced.cache_write_1h,
            ..TokenUsage::default()
        }),
        single(TokenUsage {
            cache_read: priced.cache_read,
            ..TokenUsage::default()
        }),
    ]
}

pub fn usage_report<'a, Tz: TimeZone>(
    sessions: impl Iterator<Item = &'a Session>,
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    period: UsagePeriod,
    now: DateTime<Utc>,
    tz: &Tz,
) -> UsageReport {
    let sessions: Vec<&Session> = sessions.collect();
    let buckets = match period {
        UsagePeriod::Hours24 => hour_buckets(&sessions, prices, memory, now, tz),
        UsagePeriod::Days7 | UsagePeriod::Days30 => {
            let days = if period == UsagePeriod::Days7 {
                WEEK_DAYS
            } else {
                LEDGER_MONTH_DAYS
            };
            day_buckets(&sessions, ledger, prices, memory, days, now, tz)
        }
    };
    build_report(prices, period, buckets, tz)
}

fn build_report<Tz: TimeZone>(
    prices: &PriceTable,
    period: UsagePeriod,
    buckets: Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)>,
    tz: &Tz,
) -> UsageReport {
    let mut totals = Totals::default();
    let mut points = Vec::new();
    let mut breakdown = Vec::new();
    let mut complete = true;
    for (start, rows) in buckets {
        let start_local = start.with_timezone(tz).naive_local();
        let providers = match &rows {
            Some(rows) => {
                let costs: Vec<f64> = rows.iter().map(|row| row_cost(prices, row)).collect();
                totals.add_rows(prices, rows, &costs);
                breakdown.push(TimeShare {
                    start,
                    start_local,
                    usd: costs.iter().sum(),
                    processed_tokens: rows.iter().map(|row| row.tokens.processed_tokens()).sum(),
                });
                Some(provider_usages(rows, &costs))
            }
            None => {
                complete = false;
                None
            }
        };
        points.push(UsagePoint {
            start,
            start_local,
            providers,
        });
    }
    breakdown.reverse();
    let providers = provider_shares(&totals.providers, totals.usd);
    let models = model_shares(&totals.models, totals.usd);
    UsageReport {
        period,
        points,
        complete,
        recounting: false,
        usd: totals.usd,
        processed_tokens: totals.processed_tokens,
        providers,
        tokens: totals.tokens,
        cost_by_type: totals.cost,
        cache_savings_usd: totals.cache_savings_usd,
        models,
        breakdown,
    }
}

fn provider_usages(rows: &[LedgerRow], costs: &[f64]) -> Vec<ProviderUsage> {
    let mut totals: BTreeMap<Provider, (f64, u64)> = BTreeMap::new();
    for (row, &usd) in rows.iter().zip(costs) {
        let entry = totals.entry(row.provider).or_default();
        entry.0 += usd;
        entry.1 += row.tokens.processed_tokens();
    }
    totals
        .into_iter()
        .filter(|(_, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|(provider, (usd, processed_tokens))| ProviderUsage {
            provider,
            usd,
            processed_tokens,
        })
        .collect()
}

fn provider_shares(totals: &BTreeMap<Provider, (f64, u64)>, total_usd: f64) -> Vec<ProviderShare> {
    let mut shares: Vec<ProviderShare> = totals
        .iter()
        .filter(|(_, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|(provider, (usd, processed_tokens))| ProviderShare {
            provider: *provider,
            usd: *usd,
            processed_tokens: *processed_tokens,
            share_percent: percent(*usd, total_usd),
        })
        .collect();
    shares.sort_by(|a, b| {
        b.usd
            .total_cmp(&a.usd)
            .then_with(|| a.provider.cmp(&b.provider))
    });
    shares
}

fn model_shares(
    totals: &BTreeMap<(Provider, String), (f64, u64)>,
    total_usd: f64,
) -> Vec<ModelShare> {
    let mut shares: Vec<ModelShare> = totals
        .iter()
        .filter(|(_, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|((provider, label), (usd, processed_tokens))| ModelShare {
            label: label.clone(),
            provider: *provider,
            usd: *usd,
            processed_tokens: *processed_tokens,
            share_percent: percent(*usd, total_usd),
        })
        .collect();
    shares.sort_by(|a, b| b.usd.total_cmp(&a.usd).then_with(|| a.label.cmp(&b.label)));
    shares
}

fn percent(part: f64, total: f64) -> f64 {
    if total > 0.0 {
        part / total * 100.0
    } else {
        0.0
    }
}

fn day_buckets<Tz: TimeZone>(
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    days: i64,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)> {
    let today = now.with_timezone(tz).date_naive();
    let first = add_days(today, -(days - 1));
    (0..days)
        .map(|offset| {
            let date = add_days(first, offset);
            let (start, _) = day_bounds(date, tz);
            (
                start,
                day_rows(sessions, ledger, prices, memory, date, today, tz),
            )
        })
        .collect()
}

fn hour_buckets<Tz: TimeZone>(
    sessions: &[&Session],
    prices: &PriceTable,
    memory: Memory,
    now: DateTime<Utc>,
    tz: &Tz,
) -> Vec<(DateTime<Utc>, Option<Vec<LedgerRow>>)> {
    let current = local_hour_floor(now, tz);
    (0..HOURS)
        .rev()
        .map(|back| {
            let label = current - TimeDelta::hours(back);
            let start = hour_start(tz, label);
            let end = if back == 0 {
                now
            } else {
                hour_start(tz, label + TimeDelta::hours(1))
            };
            let known = back == 0 || (memory.whole && start >= memory.since);
            let rows =
                known.then(|| summarize_day(sessions.iter().copied(), prices, start, end).rows);
            (start, rows)
        })
        .collect()
}

fn local_hour_floor<Tz: TimeZone>(now: DateTime<Utc>, tz: &Tz) -> NaiveDateTime {
    let local = now.with_timezone(tz);
    local
        .date_naive()
        .and_hms_opt(local.hour(), 0, 0)
        .expect("an hour of the local clock always exists as a naive time")
}

fn hour_start<Tz: TimeZone>(tz: &Tz, local_hour: NaiveDateTime) -> DateTime<Utc> {
    let mut shift = TimeDelta::zero();
    loop {
        match tz.from_local_datetime(&(local_hour + shift)) {
            LocalResult::Single(at) | LocalResult::Ambiguous(at, _) => {
                return at.with_timezone(&Utc);
            }
            LocalResult::None => shift += TimeDelta::hours(1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
    use crate::island::{build_snapshot, fill_month};
    use crate::ledger::LedgerDay;
    use crate::opencode::OpenCodeAnswer;
    use crate::pricing::{ModelPrice, Speed};
    use crate::session::Stream;
    use crate::settings::SpeedWindows;
    use chrono::{FixedOffset, NaiveDate};

    const OPUS: &str = "claude-opus-5-5";
    const SONNET: &str = "claude-sonnet-5-5";
    const HAIKU: &str = "claude-haiku-5-5";
    const QWEN: &str = "qwen3.8-flash-next";

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn tz(hours: i32) -> FixedOffset {
        FixedOffset::east_opt(hours * 3600).expect("valid offset")
    }

    fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    fn within(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 1e-9
    }

    fn flat_prices() -> PriceTable {
        fn entry() -> &'static str {
            r#"{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}"#
        }
        PriceTable::from_json(&format!(
            r#"{{"models":{{"claude-opus-5-5":{},"claude-sonnet-5-5":{},"claude-haiku-5-5":{}}},"families":{{"opus":"claude-opus-5-5","sonnet":"claude-sonnet-5-5","haiku":"claude-haiku-5-5"}}}}"#,
            entry(),
            entry(),
            entry()
        ))
        .expect("valid price table")
    }

    fn usage(
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write_5m: u64,
        cache_write_1h: u64,
    ) -> TokenUsage {
        TokenUsage {
            input,
            output,
            cache_read,
            cache_write_5m,
            cache_write_1h,
        }
    }

    fn empty_ledger(prices: &PriceTable) -> Ledger {
        Ledger::new(prices.tiers(), Vec::new())
    }

    fn holding(since: &str, whole: bool) -> Memory {
        Memory {
            since: utc(since),
            whole,
        }
    }

    fn claude(
        session: &mut Session,
        at: DateTime<Utc>,
        message_id: &str,
        model: &str,
        dollars_in: u64,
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
                    usage: usage(dollars_in * 1_000_000, 0, 0, 0, 0),
                    speed: Speed::Standard,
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

    fn ledger_row(
        provider: Provider,
        model: &str,
        tokens: TokenUsage,
        unreported: TokenUsage,
        reported_usd: f64,
        long_context: bool,
    ) -> LedgerRow {
        LedgerRow {
            provider,
            model: model.to_string(),
            speed: Speed::Standard,
            long_context,
            tokens,
            unreported,
            reported_usd,
        }
    }

    fn stored_day(ledger: &mut Ledger, date: NaiveDate, rows: Vec<LedgerRow>) {
        let (start, end) = day_bounds(date, &tz(0));
        ledger.insert(
            date,
            LedgerDay {
                start,
                end,
                rows,
                claude_absent: false,
            },
        );
    }

    fn store_empty_days(ledger: &mut Ledger, from: NaiveDate, to: NaiveDate) {
        let mut date = from;
        while date <= to {
            stored_day(ledger, date, Vec::new());
            date = add_days(date, 1);
        }
    }

    fn daily_session(now: DateTime<Utc>, days: i64) -> Session {
        let today = now.date_naive();
        let mut session = Session::new(Provider::Claude, "daily".to_string());
        for offset in 0..days {
            let date = add_days(today, -offset);
            let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
            claude(&mut session, noon, &format!("msg_{offset}"), OPUS, 1);
        }
        session
    }

    fn point_at<'r>(report: &'r UsageReport, start: &str) -> &'r UsagePoint {
        report
            .points
            .iter()
            .find(|point| point.start == utc(start))
            .expect("a point at that start")
    }

    fn provider_usd(point: &UsagePoint, provider: Provider) -> f64 {
        point
            .providers
            .as_ref()
            .and_then(|providers| {
                providers
                    .iter()
                    .find(|used| used.provider == provider)
                    .map(|used| used.usd)
            })
            .unwrap_or_default()
    }

    fn hour_report(sessions: &[Session], memory: Memory) -> UsageReport {
        usage_report(
            sessions.iter(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            memory,
            UsagePeriod::Hours24,
            utc("2026-12-02T12:15:00Z"),
            &tz(0),
        )
    }

    fn hourly_sessions() -> Vec<Session> {
        let mut claude_session = Session::new(Provider::Claude, "s1".to_string());
        claude(
            &mut claude_session,
            utc("2026-12-01T13:30:00Z"),
            "msg_c",
            OPUS,
            4,
        );
        claude(
            &mut claude_session,
            utc("2026-11-30T23:30:00Z"),
            "msg_d",
            OPUS,
            8,
        );
        claude(
            &mut claude_session,
            utc("2026-12-02T11:30:00Z"),
            "msg_a",
            OPUS,
            1,
        );
        claude(
            &mut claude_session,
            utc("2026-12-02T12:05:00Z"),
            "msg_b",
            OPUS,
            2,
        );
        let mut oc = Session::new(Provider::OpenCode, "oc".to_string());
        opencode(
            &mut oc,
            utc("2026-12-02T11:45:00Z"),
            "omsg_1",
            "gateway/qwen3.8-flash-next",
            usage(1_000, 500, 0, 0, 0),
            0.0123,
        );
        vec![claude_session, oc]
    }

    #[test]
    fn the_hourly_points_land_in_their_local_clock_hour() {
        let sessions = hourly_sessions();
        let report = hour_report(&sessions, holding("2026-12-01T00:00:00Z", true));
        assert_eq!(report.points.len(), 24);
        assert!(report.complete);
        assert_eq!(report.points[0].start, utc("2026-12-01T13:00:00Z"));
        assert_eq!(report.points[23].start, utc("2026-12-02T12:00:00Z"));
        for pair in report.points.windows(2) {
            assert_eq!(pair[1].start - pair[0].start, TimeDelta::hours(1));
        }
        assert!(report.points.iter().all(|point| point.providers.is_some()));
        assert!(within(
            provider_usd(point_at(&report, "2026-12-01T13:00:00Z"), Provider::Claude),
            4.0
        ));
        assert!(within(
            provider_usd(point_at(&report, "2026-12-02T11:00:00Z"), Provider::Claude),
            1.0
        ));
        assert!(within(
            provider_usd(
                point_at(&report, "2026-12-02T11:00:00Z"),
                Provider::OpenCode
            ),
            0.0123
        ));
        assert!(within(
            provider_usd(point_at(&report, "2026-12-02T12:00:00Z"), Provider::Claude),
            2.0
        ));
        assert!(
            point_at(&report, "2026-12-02T10:00:00Z")
                .providers
                .as_ref()
                .is_some_and(Vec::is_empty),
            "an empty hour is a known zero, not a gap"
        );
        assert!(within(report.usd, 7.0123), "{}", report.usd);
        assert_eq!(report.processed_tokens, 7 * 1_000_000 + 1_500);
    }

    #[test]
    fn hours_the_memory_does_not_reach_back_to_are_unknown_and_the_current_hour_stays_partial() {
        let sessions = hourly_sessions();
        let reached = hour_report(&sessions, holding("2026-12-01T12:00:00Z", true));
        assert!(reached.complete);
        assert!(reached.points.iter().all(|point| point.providers.is_some()));
        let short = hour_report(&sessions, holding("2026-12-02T12:10:00Z", true));
        assert!(!short.complete);
        assert!(
            short.points[..23]
                .iter()
                .all(|point| point.providers.is_none())
        );
        assert_eq!(
            provider_usd(&short.points[23], Provider::Claude),
            2.0,
            "the current hour is computed from memory even though memory starts inside it"
        );
        let broken = hour_report(&sessions, holding("2026-11-30T00:00:00Z", false));
        assert!(!broken.complete);
        assert!(
            broken.points[..23]
                .iter()
                .all(|point| point.providers.is_none())
        );
        assert!(broken.points[23].providers.is_some());
    }

    #[test]
    fn day_points_use_stored_ledger_days_and_the_memory_for_the_rest() {
        let mut claude_session = Session::new(Provider::Claude, "s".to_string());
        claude(
            &mut claude_session,
            utc("2026-12-01T10:00:00Z"),
            "m1",
            OPUS,
            2,
        );
        claude(
            &mut claude_session,
            utc("2026-12-02T10:00:00Z"),
            "m2",
            OPUS,
            3,
        );
        let mut ledger = empty_ledger(&flat_prices());
        store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
        stored_day(
            &mut ledger,
            naive(2026, 11, 29),
            vec![ledger_row(
                Provider::Claude,
                OPUS,
                usage(5_000_000, 0, 0, 0, 0),
                usage(5_000_000, 0, 0, 0, 0),
                0.0,
                false,
            )],
        );
        let report = usage_report(
            [&claude_session].into_iter(),
            &ledger,
            &flat_prices(),
            holding("2026-12-01T00:00:00Z", true),
            UsagePeriod::Days7,
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        assert!(report.complete);
        assert_eq!(report.points.len(), 7);
        assert!(report.points.iter().all(|point| point.providers.is_some()));
        assert!(within(
            provider_usd(point_at(&report, "2026-11-29T00:00:00Z"), Provider::Claude),
            5.0
        ));
        assert!(within(
            provider_usd(point_at(&report, "2026-12-01T00:00:00Z"), Provider::Claude),
            2.0
        ));
        assert!(within(
            provider_usd(point_at(&report, "2026-12-02T00:00:00Z"), Provider::Claude),
            3.0
        ));
        assert!(within(report.usd, 10.0));
    }

    #[test]
    fn a_missing_day_is_unknown_and_makes_the_report_incomplete() {
        let now = utc("2026-12-02T12:00:00Z");
        let daily = daily_session(now, 30);
        let report = usage_report(
            [&daily].into_iter(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            holding("2026-11-27T00:00:00Z", true),
            UsagePeriod::Days30,
            now,
            &tz(0),
        );
        assert_eq!(report.points.len(), 30);
        assert!(!report.complete);
        assert_eq!(
            report
                .points
                .iter()
                .filter(|point| point.providers.is_none())
                .count(),
            24
        );
        assert!(within(report.usd, 6.0), "{}", report.usd);
        let mut ledger = empty_ledger(&flat_prices());
        store_empty_days(&mut ledger, naive(2026, 11, 3), naive(2026, 11, 26));
        let filled = usage_report(
            [&daily].into_iter(),
            &ledger,
            &flat_prices(),
            holding("2026-11-27T00:00:00Z", true),
            UsagePeriod::Days30,
            now,
            &tz(0),
        );
        assert!(filled.complete);
        assert!(filled.points.iter().all(|point| point.providers.is_some()));
        assert!(within(filled.usd, 6.0), "{}", filled.usd);
    }

    #[test]
    fn the_thirty_day_report_totals_what_fill_month_computes() {
        let now = utc("2026-12-02T18:00:00Z");
        let mut daily = daily_session(now, 30);
        for offset in 30..32 {
            let date = add_days(now.date_naive(), -offset);
            let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
            claude(&mut daily, noon, &format!("msg_old_{offset}"), OPUS, 50);
        }
        let ledger = empty_ledger(&flat_prices());
        let memory = Memory {
            since: day_bounds(add_days(now.date_naive(), -(LEDGER_MONTH_DAYS - 1)), &tz(0)).0,
            whole: true,
        };
        let report = usage_report(
            [&daily].into_iter(),
            &ledger,
            &flat_prices(),
            memory,
            UsagePeriod::Days30,
            now,
            &tz(0),
        );
        let mut snapshot = build_snapshot(
            [&daily].iter().copied(),
            &[],
            &flat_prices(),
            &[],
            now,
            &tz(0),
            SpeedWindows::default(),
        );
        fill_month(
            &mut snapshot,
            [&daily].iter().copied(),
            &ledger,
            &flat_prices(),
            memory,
            now,
            &tz(0),
        );
        let month = snapshot
            .month_usd
            .expect("the memory holds the whole window");
        assert!(report.complete);
        assert!(within(report.usd, month), "{} vs {month}", report.usd);
        assert!(within(month, 30.0), "days outside the window must stay out");
        assert_eq!(report.processed_tokens, 30 * 1_000_000);
    }

    #[test]
    fn cost_by_type_adds_up_to_the_total_in_every_pricing_case() {
        let mut prices = PriceTable::embedded();
        prices.set_overrides(BTreeMap::from([(
            QWEN.to_string(),
            ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: 0.25,
                cache_write_5m: 0.5,
                cache_write_1h: 1.0,
                long_context: None,
            },
        )]));
        let mut ledger = empty_ledger(&prices);
        store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
        stored_day(
            &mut ledger,
            naive(2026, 12, 1),
            vec![
                ledger_row(
                    Provider::OpenCode,
                    QWEN,
                    usage(1_000_000, 200_000, 3_000_000, 100_000, 50_000),
                    usage(1_000_000, 200_000, 3_000_000, 100_000, 50_000),
                    0.0,
                    false,
                ),
                ledger_row(
                    Provider::OpenCode,
                    QWEN,
                    usage(2_000_000, 400_000, 0, 0, 0),
                    usage(2_000_000, 400_000, 0, 0, 0),
                    3.0,
                    false,
                ),
                ledger_row(
                    Provider::Claude,
                    OPUS,
                    usage(1_000_000, 100_000, 2_000_000, 10_000, 20_000),
                    usage(1_000_000, 100_000, 2_000_000, 10_000, 20_000),
                    0.0,
                    false,
                ),
                ledger_row(
                    Provider::Claude,
                    HAIKU,
                    usage(200_000, 10_000, 0, 0, 0),
                    usage(200_000, 10_000, 0, 0, 0),
                    0.0,
                    true,
                ),
                ledger_row(
                    Provider::OpenCode,
                    "glm-x",
                    usage(3_000, 900, 0, 0, 0),
                    TokenUsage::default(),
                    0.03,
                    false,
                ),
                ledger_row(
                    Provider::Claude,
                    OPUS,
                    usage(2_000_000, 0, 0, 0, 0),
                    usage(1_000_000, 0, 0, 0, 0),
                    1.5,
                    false,
                ),
            ],
        );
        let report = usage_report(
            std::iter::empty::<&Session>(),
            &ledger,
            &prices,
            holding("2026-12-02T00:00:00Z", true),
            UsagePeriod::Days7,
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        assert!(within(report.usd, 17.315), "{}", report.usd);
        assert!(within(report.cost_by_type.input, 11.1));
        assert!(within(report.cost_by_type.output, 3.225));
        assert!(within(report.cost_by_type.cache_write, 0.31));
        assert!(within(report.cost_by_type.cache_read, 1.15));
        assert!(
            within(report.cost_by_type.agent_reported, 1.53),
            "the agent price of an overridden row must stay out of the split: {}",
            report.cost_by_type.agent_reported
        );
        let split: f64 = report.cost_by_type.input
            + report.cost_by_type.output
            + report.cost_by_type.cache_write
            + report.cost_by_type.cache_read
            + report.cost_by_type.agent_reported;
        assert!(
            within(split, report.usd),
            "cost by type must add up to the total: {split} vs {}",
            report.usd
        );
        assert_eq!(report.tokens.input, 6_203_000);
        assert_eq!(report.tokens.output, 710_900);
        assert_eq!(report.tokens.cache_write, 180_000);
        assert_eq!(report.tokens.cache_read, 5_000_000);
        assert_eq!(report.processed_tokens, 12_093_900);
    }

    fn stored_report(prices: &PriceTable, rows: Vec<LedgerRow>) -> UsageReport {
        let mut ledger = empty_ledger(prices);
        store_empty_days(&mut ledger, naive(2026, 11, 26), naive(2026, 11, 30));
        stored_day(&mut ledger, naive(2026, 12, 1), rows);
        usage_report(
            std::iter::empty::<&Session>(),
            &ledger,
            prices,
            holding("2026-12-02T00:00:00Z", true),
            UsagePeriod::Days7,
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        )
    }

    fn read_row(provider: Provider, model: &str, cache_read: u64) -> LedgerRow {
        let tokens = usage(0, 0, cache_read, 0, 0);
        ledger_row(provider, model, tokens, tokens, 0.0, false)
    }

    #[test]
    fn cache_savings_is_the_read_tokens_at_the_input_rate_minus_their_own_rate() {
        let report = stored_report(
            &PriceTable::embedded(),
            vec![read_row(Provider::Claude, OPUS, 2_000_000)],
        );
        assert!(
            within(
                report.cache_savings_usd,
                2_000_000.0 * (4.0 - 0.20) / 1_000_000.0
            ),
            "{}",
            report.cache_savings_usd
        );
    }

    #[test]
    fn cache_savings_prices_each_model_at_its_own_rates() {
        let report = stored_report(
            &PriceTable::embedded(),
            vec![
                read_row(Provider::Claude, OPUS, 2_000_000),
                read_row(Provider::Claude, SONNET, 1_000_000),
            ],
        );
        assert!(
            within(
                report.cache_savings_usd,
                2_000_000.0 * (4.0 - 0.20) / 1_000_000.0 + 1_000_000.0 * (2.0 - 0.10) / 1_000_000.0
            ),
            "{}",
            report.cache_savings_usd
        );
    }

    #[test]
    fn cache_savings_follows_the_override_price_of_a_model() {
        let mut prices = PriceTable::embedded();
        prices.set_overrides(BTreeMap::from([(
            QWEN.to_string(),
            ModelPrice {
                input: 1.0,
                output: 2.0,
                cache_read: 0.25,
                cache_write_5m: 0.5,
                cache_write_1h: 1.0,
                long_context: None,
            },
        )]));
        let report = stored_report(&prices, vec![read_row(Provider::OpenCode, QWEN, 3_000_000)]);
        assert!(
            within(
                report.cache_savings_usd,
                3_000_000.0 * (1.0 - 0.25) / 1_000_000.0
            ),
            "{}",
            report.cache_savings_usd
        );
    }

    #[test]
    fn cache_savings_add_nothing_for_a_model_without_a_price() {
        let report = stored_report(
            &PriceTable::embedded(),
            vec![
                read_row(Provider::OpenCode, "glm-x", 5_000_000),
                read_row(Provider::Claude, OPUS, 2_000_000),
            ],
        );
        assert!(
            within(
                report.cache_savings_usd,
                2_000_000.0 * (4.0 - 0.20) / 1_000_000.0
            ),
            "{}",
            report.cache_savings_usd
        );
    }

    #[test]
    fn cache_savings_is_zero_without_cache_reads() {
        let priced = stored_report(
            &PriceTable::embedded(),
            vec![ledger_row(
                Provider::Claude,
                OPUS,
                usage(1_000_000, 100_000, 0, 0, 0),
                usage(1_000_000, 100_000, 0, 0, 0),
                0.0,
                false,
            )],
        );
        assert!(
            within(priced.cache_savings_usd, 0.0),
            "{}",
            priced.cache_savings_usd
        );
    }

    fn reported_read_row(model: &str, cache_read: u64) -> LedgerRow {
        ledger_row(
            Provider::OpenCode,
            model,
            usage(1_000_000, 0, cache_read, 0, 0),
            TokenUsage::default(),
            1.5,
            false,
        )
    }

    #[test]
    fn cache_savings_count_reads_the_agent_priced_when_the_model_has_a_price() {
        let report = stored_report(
            &PriceTable::embedded(),
            vec![reported_read_row(OPUS, 1_000_000)],
        );
        assert!(
            within(
                report.cache_savings_usd,
                1_000_000.0 * (4.0 - 0.20) / 1_000_000.0
            ),
            "{}",
            report.cache_savings_usd
        );
        assert!(within(report.usd, 1.5), "{}", report.usd);
    }

    #[test]
    fn cache_savings_of_agent_priced_reads_follow_a_routed_override() {
        let mut prices = PriceTable::embedded();
        prices.set_overrides(BTreeMap::from([(
            format!("gateway/{QWEN}"),
            ModelPrice {
                input: 1.0,
                cache_read: 0.25,
                ..ModelPrice::default()
            },
        )]));
        let report = stored_report(&prices, vec![reported_read_row(QWEN, 2_000_000)]);
        assert!(
            within(
                report.cache_savings_usd,
                2_000_000.0 * (1.0 - 0.25) / 1_000_000.0
            ),
            "{}",
            report.cache_savings_usd
        );
    }

    #[test]
    fn cache_savings_of_agent_priced_reads_stay_zero_without_a_price() {
        let report = stored_report(
            &PriceTable::embedded(),
            vec![reported_read_row("glm-x", 1_000_000)],
        );
        assert!(
            within(report.cache_savings_usd, 0.0),
            "{}",
            report.cache_savings_usd
        );
    }

    #[test]
    fn every_token_total_counts_processed_tokens_with_cache_reads() {
        let claude_tokens = usage(1_000, 200, 50_000, 300, 400);
        let opencode_tokens = usage(2_000, 100, 7_000, 0, 0);
        let report = stored_report(
            &PriceTable::embedded(),
            vec![
                ledger_row(
                    Provider::Claude,
                    OPUS,
                    claude_tokens,
                    claude_tokens,
                    0.0,
                    false,
                ),
                ledger_row(
                    Provider::OpenCode,
                    "glm-x",
                    opencode_tokens,
                    TokenUsage::default(),
                    0.5,
                    false,
                ),
            ],
        );
        let claude = 1_000 + 200 + 50_000 + 300 + 400;
        let opencode = 2_000 + 100 + 7_000;
        assert_eq!(report.processed_tokens, claude + opencode);
        let providers: Vec<(Provider, u64)> = report
            .providers
            .iter()
            .map(|share| (share.provider, share.processed_tokens))
            .collect();
        assert!(
            providers.contains(&(Provider::Claude, claude)),
            "{providers:?}"
        );
        assert!(
            providers.contains(&(Provider::OpenCode, opencode)),
            "{providers:?}"
        );
        let models: Vec<(&str, u64)> = report
            .models
            .iter()
            .map(|share| (share.label.as_str(), share.processed_tokens))
            .collect();
        assert!(models.contains(&(OPUS, claude)), "{models:?}");
        assert!(models.contains(&("glm-x", opencode)), "{models:?}");
        let stored_day: Vec<u64> = report
            .breakdown
            .iter()
            .map(|day| day.processed_tokens)
            .filter(|tokens| *tokens > 0)
            .collect();
        assert_eq!(stored_day, [claude + opencode]);
        let charted: u64 = report
            .points
            .iter()
            .filter_map(|point| point.providers.as_ref())
            .flatten()
            .map(|usage| usage.processed_tokens)
            .sum();
        assert_eq!(charted, claude + opencode);
    }

    fn input_row(provider: Provider, model: &str) -> LedgerRow {
        let tokens = usage(1_000, 0, 0, 0, 0);
        ledger_row(provider, model, tokens, tokens, 0.0, false)
    }

    #[test]
    fn the_model_breakdown_keeps_full_ids_apart_per_agent() {
        let report = stored_report(
            &flat_prices(),
            vec![
                input_row(Provider::Claude, OPUS),
                input_row(Provider::Claude, "claude-opus-5"),
                input_row(Provider::Claude, QWEN),
                input_row(Provider::OpenCode, QWEN),
                input_row(Provider::Claude, OPUS),
            ],
        );
        let mut rows: Vec<(Provider, &str)> = report
            .models
            .iter()
            .map(|share| (share.provider, share.label.as_str()))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            [
                (Provider::Claude, "claude-opus-5"),
                (Provider::Claude, OPUS),
                (Provider::Claude, QWEN),
                (Provider::OpenCode, QWEN),
            ]
        );
    }

    #[test]
    fn models_and_providers_order_by_money_and_their_shares_add_up_to_a_hundred_percent() {
        let mut claude_session = Session::new(Provider::Claude, "s".to_string());
        claude(
            &mut claude_session,
            utc("2026-12-02T10:00:00Z"),
            "m1",
            OPUS,
            6,
        );
        claude(
            &mut claude_session,
            utc("2026-12-02T10:30:00Z"),
            "m2",
            HAIKU,
            3,
        );
        claude(
            &mut claude_session,
            utc("2026-12-02T11:00:00Z"),
            "m3",
            SONNET,
            1,
        );
        let mut oc = Session::new(Provider::OpenCode, "oc".to_string());
        opencode(
            &mut oc,
            utc("2026-12-02T11:30:00Z"),
            "omsg_1",
            "gateway/qwen3.8-flash-next",
            usage(1_000_000, 0, 0, 0, 0),
            2.0,
        );
        let report = usage_report(
            [&claude_session, &oc].into_iter(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            holding("2026-11-26T00:00:00Z", true),
            UsagePeriod::Days7,
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        assert!(report.complete);
        let labels: Vec<&str> = report
            .models
            .iter()
            .map(|share| share.label.as_str())
            .collect();
        assert_eq!(labels, [OPUS, HAIKU, "gateway/qwen3.8-flash-next", SONNET]);
        assert!(
            report
                .models
                .windows(2)
                .all(|pair| pair[0].usd >= pair[1].usd)
        );
        assert_eq!(report.models[0].provider, Provider::Claude);
        assert_eq!(report.models[2].provider, Provider::OpenCode);
        let model_percent: f64 = report.models.iter().map(|share| share.share_percent).sum();
        assert!(within(model_percent, 100.0), "{model_percent}");
        let provider_percent: f64 = report
            .providers
            .iter()
            .map(|share| share.share_percent)
            .sum();
        assert!(within(provider_percent, 100.0), "{provider_percent}");
        let provider_usd: f64 = report.providers.iter().map(|share| share.usd).sum();
        assert!(within(provider_usd, report.usd));
        assert_eq!(report.providers[0].provider, Provider::Claude);
        assert!(within(report.providers[0].usd, 10.0));
        assert_eq!(report.providers[1].processed_tokens, 1_000_000);
    }

    #[test]
    fn the_breakdown_lists_known_points_newest_first_without_the_unknown_ones() {
        let now = utc("2026-12-02T12:00:00Z");
        let daily = daily_session(now, 30);
        let report = usage_report(
            [&daily].into_iter(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            holding("2026-11-27T00:00:00Z", true),
            UsagePeriod::Days30,
            now,
            &tz(0),
        );
        assert_eq!(report.breakdown.len(), 6);
        assert_eq!(
            report.breakdown[0].start,
            day_bounds(naive(2026, 12, 2), &tz(0)).0
        );
        assert!(
            report
                .breakdown
                .windows(2)
                .all(|pair| pair[0].start > pair[1].start)
        );
        assert!(within(report.breakdown[0].usd, 1.0));
        let point_usd: f64 = report
            .points
            .iter()
            .filter_map(|point| point.providers.as_ref())
            .map(|providers| providers.iter().map(|used| used.usd).sum::<f64>())
            .sum();
        let bucket_usd: f64 = report.breakdown.iter().map(|bucket| bucket.usd).sum();
        assert!(within(bucket_usd, point_usd));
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
            FixedOffset::east_opt(hours * 3600).expect("valid offset")
        }
    }

    impl TimeZone for Seasonal {
        type Offset = FixedOffset;

        fn from_offset(_offset: &FixedOffset) -> Seasonal {
            panic!("the test timezone is never built from an offset");
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).expect("midnight exists"))
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
            let mut valid: Vec<FixedOffset> = Vec::new();
            for hours in [self.before, self.after] {
                let candidate = *local - TimeDelta::hours(i64::from(hours));
                let wanted = tz(hours);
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

    #[test]
    fn the_day_labels_of_a_report_are_written_in_the_zone_of_its_buckets() {
        let east = tz(3);
        let report = usage_report(
            std::iter::empty::<&Session>(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            holding("2026-11-27T00:00:00Z", true),
            UsagePeriod::Days7,
            utc("2026-12-04T10:30:00Z"),
            &east,
        );
        assert!(report.complete);
        let last = report.points.last().expect("a last point");
        assert_eq!(last.start, utc("2026-12-03T21:00:00Z"));
        assert_eq!(
            last.start_local,
            naive(2026, 12, 4).and_hms_opt(0, 0, 0).expect("midnight")
        );
        let newest = report.breakdown.first().expect("a newest day");
        assert_eq!(
            newest.start_local,
            naive(2026, 12, 4).and_hms_opt(0, 0, 0).expect("midnight")
        );
    }

    #[test]
    fn the_hour_labels_of_a_report_are_written_in_the_zone_of_its_buckets() {
        let east = tz(3);
        let report = usage_report(
            std::iter::empty::<&Session>(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            holding("2026-12-03T00:00:00Z", true),
            UsagePeriod::Hours24,
            utc("2026-12-04T10:30:00Z"),
            &east,
        );
        let last = report.points.last().expect("a last point");
        assert_eq!(last.start, utc("2026-12-04T10:00:00Z"));
        assert_eq!(
            last.start_local,
            naive(2026, 12, 4).and_hms_opt(13, 0, 0).expect("an hour")
        );
    }

    #[test]
    fn the_hourly_points_survive_a_spring_forward_day() {
        let seasonal = Seasonal::new("2026-03-28T22:00:00", 2, 3);
        let mut session = Session::new(Provider::Claude, "dst".to_string());
        claude(&mut session, utc("2026-03-28T21:30:00Z"), "m1", OPUS, 1);
        claude(&mut session, utc("2026-03-28T22:30:00Z"), "m2", OPUS, 2);
        claude(&mut session, utc("2026-03-29T03:15:00Z"), "m3", OPUS, 3);
        let report = usage_report(
            [&session].into_iter(),
            &empty_ledger(&flat_prices()),
            &flat_prices(),
            holding("2026-03-28T00:00:00Z", true),
            UsagePeriod::Hours24,
            utc("2026-03-29T03:30:00Z"),
            &seasonal,
        );
        assert_eq!(report.points.len(), 24);
        assert!(report.complete);
        assert!(report.points.iter().all(|point| point.providers.is_some()));
        for pair in report.points.windows(2) {
            assert!(pair[1].start >= pair[0].start);
        }
        assert!(
            report
                .points
                .windows(2)
                .any(|pair| pair[0].start == pair[1].start),
            "the skipped local hour becomes a zero-length point at the next real instant"
        );
        assert!(within(
            provider_usd(point_at(&report, "2026-03-28T21:00:00Z"), Provider::Claude),
            1.0
        ));
        let at_jump: f64 = report
            .points
            .iter()
            .filter(|point| point.start == utc("2026-03-28T22:00:00Z"))
            .flat_map(|point| point.providers.iter().flatten())
            .map(|used| used.usd)
            .sum();
        assert!(within(at_jump, 2.0), "{at_jump}");
        assert_eq!(report.points[23].start, utc("2026-03-29T03:00:00Z"));
        assert!(within(
            report.points[23]
                .providers
                .as_ref()
                .expect("the current hour is known")
                .iter()
                .map(|used| used.usd)
                .sum::<f64>(),
            3.0
        ));
        assert!(within(report.usd, 6.0));
    }
}
