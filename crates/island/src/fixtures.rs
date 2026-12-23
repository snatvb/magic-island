use crate::*;
use chrono::{FixedOffset, TimeDelta};
use magic_island_domain::limits::LimitWindow;
use magic_island_domain::period::Period;
use magic_island_domain::period::{LEDGER_MONTH_DAYS, add_days, day_bounds};
use magic_island_domain::session::script::{Reply, Script, Step};
use magic_island_domain::session::{AnswerRecord, Lane, SubagentMeta};
use magic_island_ledger::Ledger;
use magic_island_ledger::summarize_day;
use magic_island_pricing::{ModelPrice, Speed, TokenUsage};

mod ledgered;
pub(crate) use ledgered::{ledgered_in, ledgered_reads, month_snapshot};
mod monthly;
pub(crate) use monthly::month_sessions;

pub(crate) const OPUS: &str = "claude-opus-5-5";

pub(crate) fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

pub(crate) fn tz(hours: i32) -> FixedOffset {
    FixedOffset::east_opt(hours * 3600).expect("valid offset")
}

pub(crate) fn prices() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"claude-opus-5-5":{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{"opus":"claude-opus-5-5"}}"#,
    )
    .expect("valid price table")
}

pub(crate) fn within(actual: f64, expected: f64) -> bool {
    (actual - expected).abs() < 1e-9
}

pub(crate) fn dollars(millions: u64) -> u64 {
    millions * 1_000_000
}

pub(crate) fn usage(input: u64) -> TokenUsage {
    TokenUsage {
        input,
        ..TokenUsage::default()
    }
}

pub(crate) fn push(
    session: &mut Session,
    script: &mut Script,
    records: impl IntoIterator<Item = Step>,
) {
    for record in records {
        session.apply_events(script.events(&Lane::Main, record));
    }
}

pub(crate) fn push_subagent(
    session: &mut Session,
    script: &mut Script,
    name: &str,
    records: impl IntoIterator<Item = Step>,
) {
    let lane = Lane::Subagent(name.to_string());
    for record in records {
        session.apply_events(script.events(&lane, record));
    }
}

pub(crate) fn assistant(
    at: DateTime<Utc>,
    message_id: &str,
    model: &str,
    closing: bool,
    input: u64,
) -> Step {
    Step::Reply(Reply {
        at,
        key: message_id.to_string(),
        model: model.to_string(),
        closes: closing,
        usage: usage(input),
        speed: Speed::Standard,
    })
}

pub(crate) fn finished(id: &str, model: &str, at: DateTime<Utc>, usd: u64) -> Session {
    finished_in(&mut Script::default(), id, model, at, usd)
}

pub(crate) fn finished_in(
    script: &mut Script,
    id: &str,
    model: &str,
    at: DateTime<Utc>,
    usd: u64,
) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    push(
        &mut session,
        script,
        [
            Step::Prompt {
                at: at - TimeDelta::seconds(1),
            },
            assistant(at, "msg_1", model, true, dollars(usd)),
        ],
    );
    session
}

pub(crate) fn running(id: &str, model: &str, last: DateTime<Utc>, usd: u64) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: last - TimeDelta::minutes(2),
            },
            assistant(last, "msg_1", model, false, dollars(usd)),
        ],
    );
    session
}

pub(crate) fn titled(mut session: Session, name: &str) -> Session {
    push(
        &mut session,
        &mut Script::default(),
        [Step::Title(name.to_string())],
    );
    session
}

pub(crate) fn snapshot(
    sessions: &[Session],
    limits: &[LimitWindow],
    now: &str,
    offset: i32,
) -> IslandSnapshot {
    snapshot_with_windows(sessions, limits, now, offset, SpeedWindows::default())
}

pub(crate) fn snapshot_with_windows(
    sessions: &[Session],
    limits: &[LimitWindow],
    now: &str,
    offset: i32,
    windows: SpeedWindows,
) -> IslandSnapshot {
    let claude_only = BTreeMap::from([(Provider::Claude, limits.to_vec())]);
    let limits = SnapshotLimits {
        by_provider: &claude_only,
        rings_from: Some(Provider::Claude),
        ..SnapshotLimits::default()
    };
    snapshot_from(sessions, limits, now, offset, windows)
}

pub(crate) fn snapshot_from(
    sessions: &[Session],
    limits: SnapshotLimits,
    now: &str,
    offset: i32,
    windows: SpeedWindows,
) -> IslandSnapshot {
    build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices: &prices(),
            limits,
            now: utc(now),
            tz: &tz(offset),
            windows,
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    )
}

pub(crate) fn answer_at(at: DateTime<Utc>, message_id: &str, closing: bool, output: u64) -> Step {
    Step::Reply(Reply {
        at,
        key: message_id.to_string(),
        model: OPUS.to_string(),
        closes: closing,
        usage: TokenUsage {
            output,
            ..TokenUsage::default()
        },
        speed: Speed::Standard,
    })
}

pub(crate) fn running_with_output(
    provider: Provider,
    id: &str,
    started: DateTime<Utc>,
    ended: DateTime<Utc>,
    output: u64,
) -> Session {
    let mut session = Session::new(provider, id.to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt { at: started },
            answer_at(ended, "msg_1", false, output),
        ],
    );
    session
}

pub(crate) fn sub_meta(
    description: Option<&str>,
    model: Option<&str>,
    finished: bool,
) -> SubagentMeta {
    SubagentMeta {
        description: description.map(str::to_string),
        model: model.map(str::to_string),
        finished,
    }
}

pub(crate) fn link(child: (Provider, &str), parent: (Provider, &str)) -> SessionLink {
    SessionLink {
        child: (child.0, child.1.to_string()),
        parent: (parent.0, parent.1.to_string()),
    }
}

pub(crate) fn opencode_running(id: &str, last: DateTime<Utc>, usd: u64) -> Session {
    let mut session = Session::new(Provider::OpenCode, id.to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: last - TimeDelta::minutes(2),
            },
            assistant(last, "msg_1", OPUS, false, dollars(usd)),
        ],
    );
    session
}

pub(crate) fn opencode_finished(id: &str, at: DateTime<Utc>, usd: u64) -> Session {
    let mut session = Session::new(Provider::OpenCode, id.to_string());
    let mut session_script = Script::default();
    push(
        &mut session,
        &mut session_script,
        [
            Step::Prompt {
                at: at - TimeDelta::seconds(1),
            },
            assistant(at, "msg_1", OPUS, true, dollars(usd)),
        ],
    );
    session
}

pub(crate) fn linked(sessions: &[Session], links: &[SessionLink], now: &str) -> IslandSnapshot {
    linked_in(sessions, links, now, Period::default())
}

pub(crate) fn linked_in(
    sessions: &[Session],
    links: &[SessionLink],
    now: &str,
    period: Period,
) -> IslandSnapshot {
    build_snapshot(
        sessions,
        SnapshotInput {
            links,
            prices: &prices(),
            limits: SnapshotLimits::default(),
            now: utc(now),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period,
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    )
}

pub(crate) fn snapshot_in(sessions: &[Session], now: &str, period: Period) -> IslandSnapshot {
    linked_in(sessions, &[], now, period)
}

pub(crate) fn running_collapse(snapshot: &IslandSnapshot) -> (Vec<Provider>, f64, usize) {
    match &snapshot.collapsed {
        Collapsed::Running {
            providers,
            total_usd,
            count,
        } => (providers.clone(), *total_usd, *count),
        other => panic!("expected a running collapse, got {other:?}"),
    }
}

pub(crate) fn child_of_parent() -> [SessionLink; 1] {
    [link(
        (Provider::OpenCode, "ses_child"),
        (Provider::Claude, "parent"),
    )]
}

pub(crate) fn full_ledger(sessions: &[Session], now: &str) -> Ledger {
    let zone = tz(0);
    let prices = share_prices();
    let today = utc(now).date_naive();
    let mut ledger = Ledger::new(prices.tiers(), Vec::new());
    let mut date = add_days(today, -(LEDGER_MONTH_DAYS - 1));
    while date < today {
        let (start, end) = day_bounds(date, &zone);
        ledger.insert(date, summarize_day(sessions.iter(), &prices, start, end));
        date = add_days(date, 1);
    }
    ledger
}

pub(crate) fn share_prices() -> PriceTable {
    pub(crate) fn entry() -> &'static str {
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

pub(crate) fn share_snapshot(sessions: &[Session], now: &str) -> IslandSnapshot {
    build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices: &share_prices(),
            limits: SnapshotLimits::default(),
            now: utc(now),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    )
}

pub(crate) fn labels(shares: &[Share]) -> Vec<&str> {
    shares.iter().map(|share| share.label.as_str()).collect()
}

pub(crate) fn share_sum(shares: &[Share]) -> f64 {
    shares.iter().map(|share| share.usd).sum()
}

pub(crate) fn answer(model: &str, message_id: &str, at: DateTime<Utc>, usd: u64) -> AnswerRecord {
    AnswerRecord {
        lane: Lane::Main,
        key: message_id.to_string(),
        at,
        model: model.to_string(),
        speed: Speed::Standard,
        usage: usage(dollars(usd)),
        reported_cost: None,
        started: Some(at),
        completed: Some(at),
    }
}

pub(crate) fn tokens(
    input: u64,
    output: u64,
    cache_read: u64,
    write_5m: u64,
    write_1h: u64,
) -> TokenUsage {
    TokenUsage {
        input,
        output,
        cache_read,
        cache_write_5m: write_5m,
        cache_write_1h: write_1h,
    }
}

pub(crate) fn token_sum(shares: &[Share]) -> u64 {
    shares.iter().map(|share| share.tokens).sum()
}

pub(crate) fn random_prices() -> PriceTable {
    let entry =
        r#"{"input":1.0,"output":3.0,"cache_read":0.1,"cache_write_5m":1.25,"cache_write_1h":2.0}"#;
    let mut table = PriceTable::from_json(&format!(
        r#"{{"models":{{"claude-opus-5-5":{entry},"claude-sonnet-5-5":{entry},"claude-haiku-5-5":{entry}}},"families":{{"opus":"claude-opus-5-5","sonnet":"claude-sonnet-5-5","haiku":"claude-haiku-5-5"}}}}"#
    ))
    .expect("valid price table");
    table.set_price_settings(
        BTreeMap::from([
            (
                "gateway/my-own".to_string(),
                ModelPrice {
                    input: 0.7,
                    output: 0.0,
                    cache_read: Some(0.0),
                    cache_write_5m: Some(0.0),
                    cache_write_1h: Some(0.0),
                    long_context: None,
                }
                .into(),
            ),
            (
                "claude-haiku-5-5".to_string(),
                ModelPrice {
                    input: 0.3,
                    output: 0.0,
                    cache_read: Some(0.0),
                    cache_write_5m: Some(0.0),
                    cache_write_1h: Some(0.0),
                    long_context: None,
                }
                .into(),
            ),
        ])
        .into(),
    );
    table
}

fn label_of_agent(share: &Share) -> (&str, Provider) {
    (share.label.as_str(), share.provider)
}

pub(crate) fn assert_shares_well_formed(shares: &[Share], expected: f64, what: &str) {
    let sum = share_sum(shares);
    assert!(
        (sum - expected).abs() <= 1e-9,
        "{what}: shares sum {sum} != total {expected}, diff {}",
        sum - expected
    );
    let seen: BTreeSet<(&str, Provider)> = shares.iter().map(label_of_agent).collect();
    assert_eq!(seen.len(), shares.len(), "{what}: duplicate shares");
    for pair in shares.windows(2) {
        assert!(
            pair[0].usd > pair[1].usd
                || (pair[0].usd == pair[1].usd
                    && label_of_agent(&pair[0]) < label_of_agent(&pair[1])),
            "{what}: order {pair:?}"
        );
    }
    assert!(
        shares
            .iter()
            .all(|share| share.usd > 0.0 || share.tokens > 0),
        "{what}: zero"
    );
}
