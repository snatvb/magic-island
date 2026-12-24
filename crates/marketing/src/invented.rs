use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use magic_island_agent_claude::SessionLog;
use magic_island_agent_claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord, TaskChanges};
use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::session::{Lane, Provider, Session};
use magic_island_island::usage::{UsageReport, usage_report};
use magic_island_island::{IslandSnapshot, SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::{Ledger, Memory};
use magic_island_pricing::{PriceTable, Speed, TokenUsage};
use magic_island_settings::{PERIOD, RING_CACHE_READS, Settings, SpeedWindow};

use magic_island_protocol::SpeedWindowSwitches;

mod history;

use history::{history_since, ledger, macbook_ledger, macbook_recent_sessions, recent_sessions};

const DAY: &str = "2026-12-05";
const OPUS: &str = "claude-opus-5-5";
const SONNET: &str = "claude-sonnet-5-5";
const SOL: &str = "gpt-6.2-sol";
const HYDROGEN: &str = "gemini-4-hydrogen";
const GROK: &str = "grok-4.7";
const LIVE_STEP_SECONDS: i64 = 1;
const LIVE_OUTPUT_TOKENS: u64 = 95;
const LIVE_INPUT_TOKENS: u64 = 1_000;
const LIVE_CACHE_READ_TOKENS: u64 = 60_000;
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

const WORK_PC_AGENTS: [LiveAgent; 2] = [
    LiveAgent {
        project: "ml-pipeline",
        provider: Provider::Claude,
        model: OPUS,
        started: "14:31:40",
    },
    LiveAgent {
        project: "billing-api",
        provider: Provider::Codex,
        model: SOL,
        started: "14:36:10",
    },
];

const MACBOOK_AGENTS: [LiveAgent; 2] = [
    LiveAgent {
        project: "mobile-app",
        provider: Provider::Antigravity,
        model: HYDROGEN,
        started: "14:34:25",
    },
    LiveAgent {
        project: "docs-site",
        provider: Provider::Grok,
        model: GROK,
        started: "14:38:20",
    },
];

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
    let mut log = SessionLog::default();
    for record in records {
        let events = log.events(
            &Lane::Main,
            ClaudeLine {
                cwd: Some(format!("/work/{project}")),
                record,
                tasks: TaskChanges::default(),
            },
        );
        session.apply_events(events);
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

fn live_sessions(now: DateTime<Utc>, live: &[LiveAgent]) -> impl Iterator<Item = Session> {
    live.iter().enumerate().map(move |(index, agent)| {
        session_with(
            agent.provider,
            format!("live-{index}"),
            agent.project,
            live_records(agent, now),
        )
    })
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
    sessions.extend(live_sessions(now, live));
    sessions
}

pub type Limits = BTreeMap<Provider, Vec<LimitWindow>>;

fn five_hours(used_percent: f64, now: DateTime<Utc>) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::FiveHour,
        used_percent,
        window_minutes: 300,
        resets_at: Some(now + chrono::TimeDelta::minutes(130)),
    }
}

fn week(used_percent: f64, now: DateTime<Utc>) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::SevenDay,
        used_percent,
        window_minutes: 10_080,
        resets_at: Some(now + chrono::TimeDelta::minutes(3 * 24 * 60 + 240)),
    }
}

fn claude_limits(now: DateTime<Utc>) -> Vec<LimitWindow> {
    vec![
        five_hours(FIVE_HOUR_USED_PERCENT, now),
        week(WEEK_USED_PERCENT, now),
    ]
}

pub fn work_pc_limits(now: DateTime<Utc>) -> Limits {
    BTreeMap::from([
        (Provider::Claude, claude_limits(now)),
        (Provider::Codex, vec![week(22.0, now)]),
    ])
}

pub fn macbook_limits(now: DateTime<Utc>) -> Limits {
    BTreeMap::from([
        (Provider::Grok, vec![week(41.0, now)]),
        (
            Provider::Antigravity,
            vec![five_hours(12.0, now), week(48.0, now)],
        ),
    ])
}

pub fn settings() -> Settings {
    Settings {
        show_speed: true,
        island_speed_window: SpeedWindow::S5,
        ..Settings::default()
    }
}

pub fn snapshot(now: DateTime<Utc>, live: &[LiveAgent], prices: &PriceTable) -> IslandSnapshot {
    let limits = Limits::from([(Provider::Claude, claude_limits(now))]);
    snapshot_with(
        now,
        &sessions(now, live, prices),
        &limits,
        &ledger(prices),
        prices,
    )
}

pub fn work_pc(now: DateTime<Utc>, prices: &PriceTable) -> IslandSnapshot {
    let sessions = sessions(now, &WORK_PC_AGENTS, prices);
    snapshot_with(
        now,
        &sessions,
        &work_pc_limits(now),
        &ledger(prices),
        prices,
    )
}

pub fn macbook(now: DateTime<Utc>, prices: &PriceTable) -> IslandSnapshot {
    let mut sessions = macbook_recent_sessions(prices);
    sessions.extend(live_sessions(now, &MACBOOK_AGENTS));
    snapshot_with(
        now,
        &sessions,
        &macbook_limits(now),
        &macbook_ledger(prices),
        prices,
    )
}

fn snapshot_with(
    now: DateTime<Utc>,
    sessions: &[Session],
    limits: &Limits,
    ledger: &Ledger,
    prices: &PriceTable,
) -> IslandSnapshot {
    let settings = settings();
    let speed = SpeedWindowSwitches::from_settings(&settings);
    build_snapshot(
        sessions.iter(),
        SnapshotInput {
            links: &[],
            prices,
            limits: SnapshotLimits {
                by_provider: limits,
                rings_from: Some(Provider::Claude),
                ..SnapshotLimits::default()
            },
            now,
            tz: &Utc,
            windows: speed.windows(),
            period: speed.choices().get(&PERIOD),
            ledger: Some(ledger),
            memory: Memory {
                since: history_since(),
                whole: false,
            },
            cache_reads: speed.choices().get(&RING_CACHE_READS),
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
    use magic_island_island::{Collapsed, MAX_ROWS};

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
    fn running_speed_is_in_the_plausible_range() {
        let snapshot = snapshot(at(STILL_NOW), &STILL_AGENTS, &prices());
        let speed = snapshot.live_tokens_per_second.expect("a live speed");
        assert!((80.0..=300.0).contains(&speed), "{speed}");
    }
}
