use super::*;
use chrono::Utc;
use magic_island_domain::period::{Period, PeriodWindow};
use magic_island_domain::session::{Session, TallyWindows, WindowTally};
use magic_island_island::{SnapshotInput, SnapshotLimits, build_snapshot};
use magic_island_ledger::Memory;
use magic_island_pricing::CacheReads;
use magic_island_pricing::PriceTable;
use magic_island_settings::SpeedWindows;

mod forget;
mod parse;
mod prices;
mod running;
mod subagents;
mod totals;

fn stamp(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn at(hour: u32, minute: u32) -> DateTime<Utc> {
    stamp(&format!("2026-11-30T{hour:02}:{minute:02}:00.000Z"))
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

const FULL: &str = r#"{"time":{"created":1764670000000,"firstToken":1764670001000,"streamed":1764670002000,"completed":1764670003000},
 "agent":"build","model":{"id":"qwen3.8-flash-next","providerID":"gateway","variant":"max"},
 "finish":"stop","rawFinish":"stop","cost":0.0123,
 "tokens":{"input":1200,"output":300,"reasoning":50,"cache":{"read":9000,"write":400}},
 "content":[],"snapshot":{"start":"x","end":"y","files":[]}}"#;

fn row(
    id: &str,
    parent_id: Option<&str>,
    directory: Option<&str>,
    title: Option<&str>,
    busy: Option<DateTime<Utc>>,
    idle: Option<DateTime<Utc>>,
) -> OpenCodeSessionRow {
    row_with_totals(id, parent_id, directory, title, busy, idle, None)
}

fn row_with_totals(
    id: &str,
    parent_id: Option<&str>,
    directory: Option<&str>,
    title: Option<&str>,
    busy: Option<DateTime<Utc>>,
    idle: Option<DateTime<Utc>>,
    totals: Option<SessionTotals>,
) -> OpenCodeSessionRow {
    OpenCodeSessionRow {
        id: id.to_string(),
        parent_id: parent_id.map(str::to_string),
        directory: directory.map(str::to_string),
        title: title.map(str::to_string),
        busy,
        idle,
        totals,
    }
}

fn totals(model: Option<&str>, reported_cost: f64) -> SessionTotals {
    SessionTotals {
        model: model.map(str::to_string),
        reported_cost,
    }
}

fn answer(
    session_id: &str,
    message_id: &str,
    model: &str,
    usage: TokenUsage,
    reported: f64,
) -> OpenCodeAnswer {
    OpenCodeAnswer {
        session_id: session_id.to_string(),
        message_id: message_id.to_string(),
        at: at(10, 0),
        completed: Some(at(10, 1)),
        model: model.to_string(),
        usage,
        reported_cost: reported,
        aborted: false,
    }
}

fn tool_runs(id: &str) -> OpenCodeActivity {
    OpenCodeActivity {
        session_id: id.to_string(),
        last_part: None,
        tool_running: true,
    }
}

fn usage(input: u64, output: u64) -> TokenUsage {
    TokenUsage {
        input,
        output,
        ..TokenUsage::default()
    }
}

fn priced_table() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"test-model":{"input":1.0,"output":1.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{}}"#,
    )
    .expect("valid price table")
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-9
}

fn store_with_answers(answers: impl IntoIterator<Item = OpenCodeAnswer>) -> OpenCodeStore {
    let mut store = OpenCodeStore::default();
    for answer in answers {
        store.apply_answer(answer);
    }
    store
}

fn session<'a>(store: &'a OpenCodeStore, id: &str) -> &'a Session {
    store
        .sessions()
        .find(|session| session.id() == id)
        .expect("session present")
}
