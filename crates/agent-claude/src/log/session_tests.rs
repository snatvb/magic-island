use super::*;
use chrono::{DateTime, Utc};
use magic_island_domain::period::PeriodWindow;
use magic_island_domain::session::{Provider, Session, TallyWindows, WindowTally};
use magic_island_pricing::{CacheReads, PriceTable, Speed, TokenUsage};

mod answers;
mod cost;
mod dedup;
mod models;
mod naming;
mod reset;
mod streaming;
mod subagent;
mod turns;

const ID: &str = "abcdef0123456789";

const OPUS: &str = "claude-opus-5-5";

fn at(hour: u32, minute: u32, second: u32) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&format!(
        "2026-11-30T{hour:02}:{minute:02}:{second:02}.000Z"
    ))
    .expect("valid timestamp")
    .with_timezone(&Utc)
}

fn new_session() -> Session {
    Session::new(Provider::Claude, ID.to_string())
}

fn tally_with_floor(session: &Session, prices: &PriceTable, floor: DateTime<Utc>) -> WindowTally {
    let window = PeriodWindow {
        start: floor,
        end: floor,
    };
    let windows = TallyWindows {
        today: window,
        week: window,
    };
    session.window_tally(prices, windows, CacheReads::default())
}

fn line(record: ClaudeRecord) -> ClaudeLine {
    ClaudeLine {
        cwd: None,
        record,
        tasks: TaskChanges::default(),
    }
}

fn apply_main(
    session: &mut Session,
    log: &mut SessionLog,
    records: impl IntoIterator<Item = ClaudeRecord>,
) {
    for record in records {
        session.apply_events(log.events(&Lane::Main, line(record)));
    }
}

fn apply_subagent(
    session: &mut Session,
    log: &mut SessionLog,
    name: &str,
    records: impl IntoIterator<Item = ClaudeRecord>,
) {
    let lane = Lane::Subagent(name.to_string());
    for record in records {
        session.apply_events(log.events(&lane, line(record)));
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

fn assistant(
    at: DateTime<Utc>,
    message_id: &str,
    request_id: Option<&str>,
    model: &str,
    stop_reason: Option<&str>,
    tokens: TokenUsage,
) -> ClaudeRecord {
    ClaudeRecord::Assistant(AssistantMessage {
        at,
        message_id: message_id.to_string(),
        request_id: request_id.map(str::to_string),
        model: model.to_string(),
        stop_reason: stop_reason.map(str::to_string),
        usage: tokens,
        speed: Speed::Standard,
    })
}

fn plain(at: DateTime<Utc>, message_id: &str) -> ClaudeRecord {
    assistant(at, message_id, Some("req_1"), OPUS, None, usage(0, 0))
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
}
