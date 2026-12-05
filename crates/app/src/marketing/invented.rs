use chrono::NaiveDate;
use chrono::{DateTime, Utc};
use magic_island_core::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
use magic_island_core::island::{IslandSnapshot, Memory, SnapshotInput, build_snapshot};
use magic_island_core::ledger::{Ledger, LedgerDay, LedgerRow, day_bounds};
use magic_island_core::limits::{LimitKind, LimitWindow};
use magic_island_core::pricing::{PriceTable, Speed, TokenUsage};
use magic_island_core::session::{Provider, Session, Stream};
use magic_island_core::settings::{Settings, SpeedWindow};
use magic_island_core::usage::{UsagePeriod, UsageReport, usage_report};

use crate::data::SpeedWindowSwitches;

const DAY: &str = "2026-12-05";
const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const LIVE_STEP_SECONDS: i64 = 1;
const LIVE_OUTPUT_TOKENS: u64 = 95;
const LIVE_INPUT_TOKENS: u64 = 1_000;
const LIVE_CACHE_READ_TOKENS: u64 = 60_000;
const MILLION: u64 = 1_000_000;
const CATEGORY_SHARES: [f64; 4] = [0.35, 0.30, 0.25, 0.10];
const RECENT_DAYS_SKIPPED: usize = 23;
const RECENT_PROJECTS: [&str; 3] = ["acme-web", "billing-api", "docs-site"];
const BURST_REPLY_SECONDS: i64 = 30;
const FIVE_HOUR_USED_PERCENT: f64 = 35.0;
const WEEK_USED_PERCENT: f64 = 60.0;

pub struct Burst {
    pub at: &'static str,
    pub output_k: u64,
    pub input_k: u64,
    pub cache_read_k: u64,
}

pub struct PastSession {
    pub project: &'static str,
    pub provider: Provider,
    pub model: &'static str,
    pub bursts: &'static [Burst],
}

pub struct LiveAgent {
    pub project: &'static str,
    pub provider: Provider,
    pub model: &'static str,
    pub started: &'static str,
}

const fn burst(at: &'static str, output_k: u64, input_k: u64, cache_read_k: u64) -> Burst {
    Burst {
        at,
        output_k,
        input_k,
        cache_read_k,
    }
}

pub const HISTORY: [PastSession; 6] = [
    PastSession {
        project: "acme-web",
        provider: Provider::Claude,
        model: OPUS,
        bursts: &[
            burst("08:12:00", 156, 1_170, 5_460),
            burst("09:47:00", 124, 910, 4_030),
            burst("11:05:00", 182, 1_430, 7_020),
        ],
    },
    PastSession {
        project: "billing-api",
        provider: Provider::Claude,
        model: SONNET,
        bursts: &[
            burst("08:40:00", 78, 650, 2_990),
            burst("10:22:00", 98, 832, 3_770),
            burst("13:15:00", 68, 559, 2_340),
        ],
    },
    PastSession {
        project: "docs-site",
        provider: Provider::OpenCode,
        model: SONNET,
        bursts: &[
            burst("09:05:00", 58, 494, 2_080),
            burst("12:30:00", 49, 403, 1_560),
        ],
    },
    PastSession {
        project: "ml-pipeline",
        provider: Provider::Claude,
        model: OPUS,
        bursts: &[
            burst("08:55:00", 143, 1_066, 5_070),
            burst("12:05:00", 114, 897, 3_640),
        ],
    },
    PastSession {
        project: "acme-web",
        provider: Provider::OpenCode,
        model: SONNET,
        bursts: &[
            burst("10:50:00", 52, 455, 1_820),
            burst("13:40:00", 43, 364, 1_430),
        ],
    },
    PastSession {
        project: "docs-site",
        provider: Provider::Claude,
        model: SONNET,
        bursts: &[burst("14:05:00", 47, 406, 1_521)],
    },
];

pub const VIDEO_START: &str = "14:30:00";
pub const STILL_NOW: &str = "14:40:00";

pub const VIDEO_AGENTS: [LiveAgent; 2] = [
    LiveAgent {
        project: "acme-web",
        provider: Provider::Claude,
        model: OPUS,
        started: "14:30:02",
    },
    LiveAgent {
        project: "billing-api",
        provider: Provider::Claude,
        model: SONNET,
        started: "14:30:06",
    },
];

pub const STILL_AGENTS: [LiveAgent; 3] = [
    LiveAgent {
        project: "ml-pipeline",
        provider: Provider::Claude,
        model: OPUS,
        started: "14:31:40",
    },
    LiveAgent {
        project: "acme-web",
        provider: Provider::Claude,
        model: OPUS,
        started: "14:36:10",
    },
    LiveAgent {
        project: "docs-site",
        provider: Provider::OpenCode,
        model: SONNET,
        started: "14:38:20",
    },
];

const HISTORY_FIRST_DAY: (i32, u32, u32) = (2026, 11, 6);
const HISTORY_DAILY_USD: [f64; 29] = [
    72.40, 24.15, 20.40, 64.10, 81.25, 58.70, 69.35, 77.90, 26.60, 21.45, 66.05, 88.30, 52.15,
    74.60, 61.25, 29.90, 23.35, 70.80, 85.10, 57.40, 79.65, 46.20, 27.75, 20.90, 63.45, 90.00,
    68.25, 75.10, 83.55,
];
const HISTORY_SPLIT: [(Provider, &str, f64); 3] = [
    (Provider::Claude, OPUS, 0.55),
    (Provider::Claude, SONNET, 0.30),
    (Provider::OpenCode, SONNET, 0.15),
];

fn history_first_day() -> NaiveDate {
    let (year, month, day) = HISTORY_FIRST_DAY;
    NaiveDate::from_ymd_opt(year, month, day).expect("valid history day")
}

pub fn history_since() -> DateTime<Utc> {
    day_bounds(history_first_day(), &Utc).0
}

fn priced_usage(prices: &PriceTable, model: &str, usd: f64) -> TokenUsage {
    let category = |piece: TokenUsage, share: f64| -> u64 {
        let per_million = prices
            .cost_of_tokens(model, &piece, Speed::Standard, false)
            .unwrap_or_default();
        (usd * share / per_million * MILLION as f64) as u64
    };
    TokenUsage {
        input: category(
            TokenUsage {
                input: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[0],
        ),
        output: category(
            TokenUsage {
                output: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[1],
        ),
        cache_read: category(
            TokenUsage {
                cache_read: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[2],
        ),
        cache_write_5m: category(
            TokenUsage {
                cache_write_5m: MILLION,
                ..TokenUsage::default()
            },
            CATEGORY_SHARES[3],
        ),
        ..TokenUsage::default()
    }
}

fn history_row(prices: &PriceTable, provider: Provider, model: &str, spend: f64) -> LedgerRow {
    let usage = priced_usage(prices, model, spend);
    LedgerRow {
        provider,
        session: format!("history-{model}-{provider:?}"),
        model: model.to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: usage,
        unreported: usage,
        reported_usd: 0.0,
    }
}

fn history_day(prices: &PriceTable, date: NaiveDate, usd: f64) -> LedgerDay {
    let (start, end) = day_bounds(date, &Utc);
    LedgerDay {
        start,
        end,
        rows: HISTORY_SPLIT
            .iter()
            .map(|(provider, model, share)| history_row(prices, *provider, model, usd * share))
            .collect(),
        claude_absent: false,
        sessions: Vec::new(),
    }
}

pub fn ledger(prices: &PriceTable) -> Ledger {
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    for (offset, usd) in HISTORY_DAILY_USD.iter().enumerate() {
        let date = history_first_day() + chrono::Days::new(offset as u64);
        ledger.insert(date, history_day(prices, date, *usd));
    }
    ledger
}

fn recent_sessions(prices: &PriceTable) -> Vec<Session> {
    let mut sessions = Vec::new();
    for (offset, usd) in HISTORY_DAILY_USD
        .iter()
        .enumerate()
        .skip(RECENT_DAYS_SKIPPED)
    {
        let date = history_first_day() + chrono::Days::new(offset as u64);
        let noon = day_bounds(date, &Utc).0 + chrono::TimeDelta::hours(12);
        for (index, (provider, model, share)) in HISTORY_SPLIT.iter().enumerate() {
            let usage = priced_usage(prices, model, usd * share);
            let id = format!("recent-{offset}-{index}");
            let records = [
                ClaudeRecord::Prompt { at: noon },
                assistant(
                    noon + chrono::TimeDelta::seconds(BURST_REPLY_SECONDS),
                    format!("{id}-reply"),
                    model,
                    true,
                    usage,
                ),
            ];
            sessions.push(session_with(*provider, id, RECENT_PROJECTS[index], records));
        }
    }
    sessions
}

pub fn at(clock: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!("{DAY}T{clock}Z"))
        .expect("valid clock")
        .with_timezone(&Utc)
}

pub fn prices() -> PriceTable {
    PriceTable::embedded()
}

fn assistant(
    at: DateTime<Utc>,
    message_id: String,
    model: &str,
    closing: bool,
    usage: TokenUsage,
) -> ClaudeRecord {
    ClaudeRecord::Assistant(AssistantMessage {
        at,
        message_id,
        request_id: Some("req".to_string()),
        model: model.to_string(),
        stop_reason: closing.then(|| "end_turn".to_string()),
        usage,
        speed: Speed::Standard,
    })
}

fn usage(input: u64, output: u64, cache_read: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        ..TokenUsage::default()
    }
}

fn session_with(
    provider: Provider,
    id: String,
    project: &str,
    records: impl IntoIterator<Item = ClaudeRecord>,
) -> Session {
    let mut session = Session::new(provider, id);
    for record in records {
        session.apply(
            &Stream::Main,
            ClaudeLine {
                cwd: Some(format!("/work/{project}")),
                record,
            },
        );
    }
    session
}

fn past_records(past: &PastSession, now: DateTime<Utc>) -> Vec<ClaudeRecord> {
    let mut records = Vec::new();
    for (index, burst) in past.bursts.iter().enumerate() {
        let started = at(burst.at);
        if started > now {
            continue;
        }
        records.push(ClaudeRecord::Prompt { at: started });
        records.push(assistant(
            started + chrono::TimeDelta::seconds(BURST_REPLY_SECONDS),
            format!("{}-{index}", past.project),
            past.model,
            true,
            usage(
                burst.input_k * 1_000,
                burst.output_k * 1_000,
                burst.cache_read_k * 1_000,
            ),
        ));
    }
    records
}

fn live_records(agent: &LiveAgent, now: DateTime<Utc>) -> Vec<ClaudeRecord> {
    let started = at(agent.started);
    if started > now {
        return Vec::new();
    }
    let mut records = vec![ClaudeRecord::Prompt { at: started }];
    let steps = (now - started).num_seconds() / LIVE_STEP_SECONDS;
    for step in 1..=steps {
        records.push(assistant(
            started + chrono::TimeDelta::seconds(step * LIVE_STEP_SECONDS),
            format!("{}-live-{step}", agent.project),
            agent.model,
            false,
            usage(
                LIVE_INPUT_TOKENS,
                LIVE_OUTPUT_TOKENS,
                LIVE_CACHE_READ_TOKENS,
            ),
        ));
    }
    records
}

pub fn sessions(now: DateTime<Utc>, live: &[LiveAgent], prices: &PriceTable) -> Vec<Session> {
    let mut sessions = recent_sessions(prices);
    for (index, past) in HISTORY.iter().enumerate() {
        sessions.push(session_with(
            past.provider,
            format!("past-{index}"),
            past.project,
            past_records(past, now),
        ));
    }
    for (index, agent) in live.iter().enumerate() {
        sessions.push(session_with(
            agent.provider,
            format!("live-{index}"),
            agent.project,
            live_records(agent, now),
        ));
    }
    sessions
}

pub fn limits(now: DateTime<Utc>) -> Vec<LimitWindow> {
    vec![
        LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent: FIVE_HOUR_USED_PERCENT,
            window_minutes: 300,
            resets_at: now + chrono::TimeDelta::minutes(130),
        },
        LimitWindow {
            kind: LimitKind::SevenDay,
            used_percent: WEEK_USED_PERCENT,
            window_minutes: 10_080,
            resets_at: now + chrono::TimeDelta::minutes(3 * 24 * 60 + 240),
        },
    ]
}

pub fn settings() -> Settings {
    Settings {
        show_speed: true,
        island_speed_window: SpeedWindow::S5,
        ..Settings::default()
    }
}

pub fn snapshot(now: DateTime<Utc>, live: &[LiveAgent], prices: &PriceTable) -> IslandSnapshot {
    let settings = settings();
    let speed = SpeedWindowSwitches::from_settings(&settings);
    let sessions = sessions(now, live, prices);
    let ledger = ledger(prices);
    build_snapshot(
        sessions.iter(),
        SnapshotInput {
            links: &[],
            prices,
            limits: &limits(now),
            now,
            tz: &Utc,
            windows: speed.windows(),
            period: speed.period(),
            ledger: Some(&ledger),
            memory: Memory {
                since: history_since(),
                whole: false,
            },
        },
    )
}

pub fn usage_page(now: DateTime<Utc>, live: &[LiveAgent], prices: &PriceTable) -> UsageReport {
    let sessions = sessions(now, live, prices);
    let ledger = ledger(prices);
    usage_report(
        sessions.iter(),
        &ledger,
        prices,
        Memory {
            since: history_since(),
            whole: false,
        },
        UsagePeriod::Days30,
        now,
        &Utc,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use magic_island_core::island::{Collapsed, MAX_ROWS};

    const CENT: f64 = 0.01;

    pub fn history_total() -> f64 {
        HISTORY_DAILY_USD.iter().sum()
    }

    pub fn recent_total() -> f64 {
        HISTORY_DAILY_USD[RECENT_DAYS_SKIPPED..].iter().sum()
    }

    fn idle_total(snapshot: &IslandSnapshot) -> f64 {
        match snapshot.collapsed {
            Collapsed::Idle { usd: Some(usd) } => usd,
            ref other => panic!("expected an idle total, got {other:?}"),
        }
    }

    #[test]
    fn idle_day_total_is_plausible() {
        let snapshot = snapshot(at(VIDEO_START), &[], &prices());
        let total = idle_total(&snapshot);
        assert!((40.0..=80.0).contains(&total), "today {total}");
        assert!(
            (40.0..=80.0).contains(&snapshot.today_usd),
            "{}",
            snapshot.today_usd
        );
    }

    #[test]
    fn still_shows_three_agents_running() {
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices());
        match snapshot.collapsed {
            Collapsed::Running { count, .. } => assert_eq!(count, 3),
            ref other => panic!("expected running agents, got {other:?}"),
        }
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
    }

    #[test]
    fn thirty_day_total_is_the_history_plus_today() {
        let prices = prices();
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices);
        let month = snapshot.month_usd.expect("a 30-day total");
        assert!(
            (month - (history_total() + snapshot.today_usd)).abs() < CENT,
            "{month}"
        );
    }

    #[test]
    fn seven_day_total_is_six_stored_days_plus_today() {
        let prices = prices();
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices);
        let week = snapshot.week_usd;
        assert!(
            (week - (recent_total() + snapshot.today_usd)).abs() < CENT,
            "{week}"
        );
    }

    #[test]
    fn seven_day_total_sits_between_today_and_thirty_days() {
        let prices = prices();
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices);
        let month = snapshot.month_usd.expect("a 30-day total");
        assert!(snapshot.today_usd < snapshot.week_usd && snapshot.week_usd < month);
    }

    #[test]
    fn usage_chart_has_thirty_stored_days() {
        let report = usage_page(at(STILL_NOW), &STILL_AGENTS, &prices());
        assert_eq!(report.points.len(), 30);
        assert!(report.complete);
    }

    #[test]
    fn running_speed_is_in_the_plausible_range() {
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices());
        let speed = snapshot.live_tokens_per_second.expect("a live speed");
        assert!((80.0..=300.0).contains(&speed), "{speed}");
    }
}
