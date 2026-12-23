use super::*;

use magic_island_agent_codex::CodexSpec;
use magic_island_domain::limits::LimitKind;
use magic_island_domain::period::UsagePeriod;
use magic_island_domain::period::day_bounds;
use magic_island_ledger::{LedgerDay, LedgerRow};
use magic_island_pricing::{Speed, TokenUsage};
use magic_island_protocol::ViewSettings;
use magic_island_settings::AgentSwitches;

const NOW: &str = "2026-12-02T12:00:00Z";
const CODEX_ID: &str = "01a23283-ce7f-7ac0-8c41-2b6ae605893c";

fn codex_rollout() -> String {
    [
        r#"{"type":"session_meta","timestamp":"2026-12-02T10:00:00.000Z","payload":{"id":"01a23283-ce7f-7ac0-8c41-2b6ae605893c","cwd":"/work/app","source":"vscode"}}"#,
        r#"{"type":"turn_context","timestamp":"2026-12-02T10:00:02.000Z","payload":{"model":"gpt-6.2-sol","service_tier":null}}"#,
        r#"{"type":"token_usage_record","timestamp":"2026-12-02T10:00:03.000Z","payload":{"response_id":"resp_p","usage":{"input_tokens":1000000,"cached_input_tokens":0,"cache_write_input_tokens":0,"output_tokens":0}}}"#,
    ]
    .map(|line| format!("{line}\n"))
    .concat()
}

fn codex_source(root: &TempRoot) -> DataSource<Utc> {
    root.write(
        "p/a.jsonl",
        &dated_session("2026-12-02", "msg_claude"),
        Some(epoch("2026-12-02T10:01:00Z")),
    );
    root.write(
        &format!("codex/sessions/rollout-2026-12-02T10-00-00-{CODEX_ID}.jsonl"),
        &codex_rollout(),
        Some(epoch("2026-12-02T10:02:00Z")),
    );
    let (_, clock) = movable_clock(utc(NOW));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(CodexSpec::new(root.path.join("codex"))));
    source.cold_scan().expect("the scan succeeds");
    source
}

fn has_provider(snapshot: &IslandSnapshot, provider: Provider) -> bool {
    snapshot.rows.iter().any(|row| row.provider == provider)
}

fn processed(source: &DataSource<Utc>, period: UsagePeriod) -> u64 {
    source.usage_report(period).processed_tokens
}

fn sessions_off(provider: Provider) -> AgentSwitches {
    let mut agents = AgentSwitches::default();
    agents.toggle_sessions(provider.key());
    agents
}

fn limits_off(provider: Provider) -> AgentSwitches {
    let mut agents = AgentSwitches::default();
    agents.toggle_limits(provider.key());
    agents
}

fn five_hour(used_percent: f64) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::FiveHour,
        used_percent,
        window_minutes: 300,
        resets_at: Some(utc("2026-12-02T13:00:00Z")),
    }
}

fn fuller_used(snapshot: &IslandSnapshot) -> Option<f64> {
    snapshot.rings.fuller.as_ref().map(|ring| ring.used_percent)
}

#[test]
fn a_switched_off_agent_sessions_leave_the_snapshot_and_the_usage_report() {
    let root = TempRoot::new("switch-sessions");
    let source = codex_source(&root);
    let switches = source.speed_switches();
    assert_eq!(processed(&source, UsagePeriod::Days7), 2_000_000);
    assert!(has_provider(&source.snapshot(), Provider::Codex));

    switches.set_agents(sessions_off(Provider::Codex));
    assert_eq!(processed(&source, UsagePeriod::Days7), 1_000_000);
    let snapshot = source.snapshot();
    assert!(!has_provider(&snapshot, Provider::Codex));
    assert!(has_provider(&snapshot, Provider::Claude));

    switches.set_agents(AgentSwitches::default());
    assert_eq!(processed(&source, UsagePeriod::Days7), 2_000_000);
    assert!(has_provider(&source.snapshot(), Provider::Codex));
}

fn source_with_a_codex_ledger_day(name: &str) -> (TempRoot, DataSource<Utc>) {
    let root = TempRoot::new(name);
    root.write(
        "p/a.jsonl",
        &dated_session("2026-12-02", "msg_claude"),
        Some(epoch("2026-12-02T10:01:00Z")),
    );
    let (_, clock) = movable_clock(utc(NOW));
    let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
    let (start, end) = day_bounds(day_of("2026-11-30T00:00:00Z"), &Utc);
    let mut day = LedgerDay::empty(start, end);
    day.rows.push(LedgerRow {
        provider: Provider::Codex,
        session: "codex-session".to_string(),
        model: "gpt-6.2-sol".to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: TokenUsage {
            input: 1_000_000,
            ..Default::default()
        },
        unreported: TokenUsage::default(),
        reported_usd: 0.0,
    });
    ledger.insert(day_of("2026-11-30T00:00:00Z"), day);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger,
        memory_since: memory_floor(utc(NOW), &Utc),
    });
    source.cold_scan().expect("the scan succeeds");
    (root, source)
}

#[test]
fn a_switched_off_agent_ledger_days_leave_the_thirty_day_total() {
    let (_root, source) = source_with_a_codex_ledger_day("switch-ledger");
    let switches = source.speed_switches();
    assert_eq!(processed(&source, UsagePeriod::Days30), 2_000_000);

    switches.set_agents(sessions_off(Provider::Codex));
    assert_eq!(processed(&source, UsagePeriod::Days30), 1_000_000);

    switches.set_agents(AgentSwitches::default());
    assert_eq!(processed(&source, UsagePeriod::Days30), 2_000_000);
}

#[test]
fn a_switched_off_agent_limits_leave_the_groups_and_the_rings() {
    let root = TempRoot::new("switch-limits");
    let (_, clock) = movable_clock(utc(NOW));
    let mut source = root.source(clock);
    source.set_limits(Provider::Claude, vec![five_hour(30.0)], None);
    source.set_limits(Provider::Codex, vec![five_hour(70.0)], None);
    let switches = source.speed_switches();
    let shown = source.snapshot();
    assert_eq!(shown.limit_groups.len(), 2);
    assert_eq!(fuller_used(&shown), Some(70.0));

    switches.set_agents(limits_off(Provider::Codex));
    let hidden = source.snapshot();
    assert_eq!(hidden.limit_groups.len(), 1);
    assert_eq!(hidden.limit_groups[0].provider, Provider::Claude);
    assert_eq!(fuller_used(&hidden), Some(30.0));

    switches.set_agents(AgentSwitches::default());
    let restored = source.snapshot();
    assert_eq!(restored.limit_groups.len(), 2);
    assert_eq!(fuller_used(&restored), Some(70.0));
}

#[test]
fn ledger_days_in_a_report_for_a_peer_follow_the_switches_of_the_peer() {
    let (_root, source) = source_with_a_codex_ledger_day("switch-peer-ledger");
    for (own_off, peer_off, tokens) in [
        (
            AgentSwitches::default(),
            sessions_off(Provider::Codex),
            1_000_000,
        ),
        (
            sessions_off(Provider::Codex),
            AgentSwitches::default(),
            2_000_000,
        ),
    ] {
        source.speed_switches().set_agents(own_off);
        let view = source.peer_view(&ViewSettings {
            agents: peer_off,
            ..ViewSettings::default()
        });
        let report = source.usage_report_for(&view, UsagePeriod::Days30);
        assert_eq!(report.processed_tokens, tokens);
    }
}
