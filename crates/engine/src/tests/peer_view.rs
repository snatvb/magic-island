use super::*;

use std::collections::BTreeMap;

use magic_island_agent_codex::CodexSpec;
use magic_island_domain::period::{Period, day_bounds};
use magic_island_island::{SessionRow, Share};
use magic_island_ledger::{LedgerDay, LedgerRow};
use magic_island_pricing::{CacheReads, ModelPrice, Speed, Tier, TokenUsage};
use magic_island_protocol::ViewSettings;
use magic_island_settings::{AgentSwitches, ShareWindow, SpeedWindow, SpeedWindows};

const NOW: &str = "2026-12-02T12:00:00Z";
const CODEX_ID: &str = "01a23283-ce7f-7ac0-8c41-2b6ae605893c";
const OPUS: &str = "claude-opus-5-5";
const OPUS_BUILTIN_USD: f64 = 4.0;

fn codex_rollout() -> String {
    [
        r#"{"type":"session_meta","timestamp":"2026-12-02T10:00:00.000Z","payload":{"id":"01a23283-ce7f-7ac0-8c41-2b6ae605893c","cwd":"/work/app","source":"vscode"}}"#,
        r#"{"type":"turn_context","timestamp":"2026-12-02T10:00:02.000Z","payload":{"model":"gpt-6.2-sol","service_tier":null}}"#,
        r#"{"type":"token_usage_record","timestamp":"2026-12-02T10:00:03.000Z","payload":{"response_id":"resp_p","usage":{"input_tokens":2250000,"cached_input_tokens":1250000,"cache_write_input_tokens":0,"output_tokens":0}}}"#,
    ]
    .join("\n")
}

fn running_session() -> String {
    let answer =
        |at: &str, id: &str| assistant(at, id, "claude-sonnet-5-5", "tool_use", 500_000, 12_500);
    [
        prompt("2026-12-02T11:55:30.000Z"),
        answer("2026-12-02T11:56:30.000Z", "msg_slow"),
        prompt("2026-12-02T11:59:50.000Z"),
        answer("2026-12-02T11:59:58.000Z", "msg_fast"),
    ]
    .join("\n")
}

fn peer_logs(name: &str) -> TempRoot {
    let root = TempRoot::new(name);
    root.write(
        "p/today.jsonl",
        &dated_session("2026-12-02", "msg_today"),
        Some(epoch("2026-12-02T10:01:00Z")),
    );
    root.write(
        "p/earlier.jsonl",
        &dated_session("2026-11-29", "msg_earlier"),
        Some(epoch("2026-11-29T10:01:00Z")),
    );
    root.write(
        "p/running.jsonl",
        &running_session(),
        Some(epoch("2026-12-02T11:59:58Z")),
    );
    root.write(
        &format!("codex/sessions/rollout-2026-12-02T10-00-00-{CODEX_ID}.jsonl"),
        &codex_rollout(),
        Some(epoch("2026-12-02T10:02:00Z")),
    );
    root
}

fn ledger_with_an_old_codex_day() -> Ledger {
    let mut ledger = preseeded_ledger(utc(NOW), &[]);
    let date = far_day();
    let (start, end) = day_bounds(date, &Utc);
    let mut day = LedgerDay::empty(start, end);
    day.rows.push(LedgerRow {
        provider: Provider::Codex,
        session: "codex-old".to_string(),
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
    ledger.insert(date, day);
    ledger
}

fn five_hour(used_percent: f64) -> LimitWindow {
    LimitWindow {
        kind: LimitKind::FiveHour,
        used_percent,
        window_minutes: 300,
        resets_at: Some(utc("2026-12-02T13:00:00Z")),
    }
}

fn source_with(root: &TempRoot, settings: &ViewSettings) -> DataSource<Utc> {
    let (_, clock) = movable_clock(utc(NOW));
    let mut source = root
        .source(clock)
        .with_agent(Arc::new(CodexSpec::new(root.path.join("codex"))))
        .with_ledger(LedgerConfig {
            path: None,
            ledger: ledger_with_an_old_codex_day(),
            memory_since: memory_floor(utc(NOW), &Utc),
        })
        .with_speed_switches(settings.switches());
    source.set_price_settings(settings.prices.clone());
    source.cold_scan().expect("the scan succeeds");
    source.set_limits(Provider::Claude, vec![five_hour(30.0)], None);
    source.set_limits(
        Provider::Codex,
        vec![five_hour(70.0)],
        Some("codex problem".to_string()),
    );
    source
}

struct Views {
    own: IslandSnapshot,
    viewer: IslandSnapshot,
}

fn views(name: &str, peer: &ViewSettings, viewer: &ViewSettings) -> Views {
    let root = peer_logs(name);
    let source = source_with(&root, peer);
    let own = source.snapshot();
    let seen = source.snapshot_for(&source.peer_view(viewer));

    assert_eq!(seen, source_with(&root, viewer).snapshot(), "{name}");
    assert_ne!(seen, own, "{name}");
    assert_eq!(source.snapshot(), own, "{name}");
    Views { own, viewer: seen }
}

fn row<'a>(snapshot: &'a IslandSnapshot, id: &str) -> Option<&'a SessionRow> {
    snapshot.rows.iter().find(|row| row.id == id)
}

fn today_session_usd(snapshot: &IslandSnapshot) -> f64 {
    row(snapshot, "today")
        .expect("today's session is listed")
        .cost_usd
}

fn has_label(shares: &[Share], label: &str) -> bool {
    shares.iter().any(|share| share.label == label)
}

fn opus_override(input: f64) -> PriceSettings {
    let price = ModelPrice {
        input,
        ..ModelPrice::default()
    };
    BTreeMap::from([(OPUS.to_string(), price.into())]).into()
}

fn opus_override_in_group(input: f64, group: &str) -> PriceSettings {
    PriceSettings {
        groups: BTreeMap::from([(group.to_string(), vec![OPUS.to_string()])]),
        ..opus_override(input)
    }
}

fn with_prices(prices: PriceSettings) -> ViewSettings {
    ViewSettings {
        prices,
        ..ViewSettings::default()
    }
}

#[test]
fn a_viewer_on_seven_days_sees_the_older_session_of_a_peer_on_today() {
    let peer = ViewSettings {
        period: Period::Today,
        ..ViewSettings::default()
    };
    let viewer = ViewSettings {
        period: Period::Days7,
        ..ViewSettings::default()
    };

    let views = views("view-period", &peer, &viewer);

    assert!(row(&views.own, "earlier").is_none());
    assert!(row(&views.viewer, "earlier").is_some());
}

#[test]
fn each_view_setting_reaches_the_viewers_snapshot() {
    let base = ViewSettings::default();
    let mut limits_off = AgentSwitches::default();
    limits_off.toggle_limits(Provider::Codex.key());
    let cases = [
        (
            "view-island-window",
            ViewSettings {
                windows: SpeedWindows {
                    island: SpeedWindow::S5,
                    ..base.windows
                },
                ..base.clone()
            },
        ),
        (
            "view-row-window",
            ViewSettings {
                windows: SpeedWindows {
                    row: SpeedWindow::S5,
                    ..base.windows
                },
                ..base.clone()
            },
        ),
        (
            "view-cache-reads",
            ViewSettings {
                cache_reads: CacheReads::Skipped,
                ..base.clone()
            },
        ),
        (
            "view-share-window",
            ViewSettings {
                share_window: ShareWindow::FiveHour,
                ..base.clone()
            },
        ),
        (
            "view-limits-off",
            ViewSettings {
                agents: limits_off,
                ..base.clone()
            },
        ),
    ];
    for (name, viewer) in cases {
        views(name, &base, &viewer);
    }
}

#[test]
fn a_viewer_without_codex_sessions_gets_no_codex_rows_or_dollars() {
    let period = Period::Days30;
    let mut agents = AgentSwitches::default();
    agents.toggle_sessions(Provider::Codex.key());
    let peer = ViewSettings {
        period,
        ..ViewSettings::default()
    };
    let viewer = ViewSettings {
        period,
        agents,
        ..ViewSettings::default()
    };

    let views = views("view-codex-off", &peer, &viewer);

    let codex = Provider::Codex.name();
    let codex_traces = |snapshot: &IslandSnapshot| {
        [
            snapshot
                .rows
                .iter()
                .any(|row| row.provider == Provider::Codex),
            has_label(&snapshot.today_agents, codex),
            has_label(&snapshot.week_agents, codex),
            has_label(&snapshot.month_agents, codex),
        ]
    };
    assert_eq!(codex_traces(&views.own), [true; 4]);
    assert_eq!(codex_traces(&views.viewer), [false; 4]);
}

#[test]
fn the_viewers_override_and_group_replace_those_of_the_peer() {
    let cases = [
        (
            "view-prices-viewer",
            PriceSettings::default(),
            opus_override_in_group(7.0, "viewer-group"),
            7.0,
            "viewer-group",
        ),
        (
            "view-prices-peer",
            opus_override_in_group(1.0, "peer-group"),
            PriceSettings::default(),
            OPUS_BUILTIN_USD,
            "opus",
        ),
        (
            "view-prices-both",
            opus_override_in_group(1.0, "peer-group"),
            opus_override_in_group(7.0, "viewer-group"),
            7.0,
            "viewer-group",
        ),
    ];
    for (name, peer, viewer, usd, label) in cases {
        let views = views(name, &with_prices(peer), &with_prices(viewer));

        let cost = today_session_usd(&views.viewer);
        assert!(within(cost, usd), "{name}: {cost}");
        assert!(
            has_label(&views.viewer.today_models, label),
            "{name}: {:?}",
            views.viewer.today_models
        );
    }
}

#[test]
fn a_viewers_long_context_threshold_prices_the_session_and_leaves_the_peers_ledger() {
    let long_context = Tier {
        above_prompt_tokens: 500_000,
        price: ModelPrice {
            input: 9.0,
            ..ModelPrice::default()
        },
    };
    let price = ModelPrice {
        input: 3.0,
        long_context: Some(Box::new(long_context)),
        ..ModelPrice::default()
    };
    let viewer = with_prices(BTreeMap::from([(OPUS.to_string(), price.into())]).into());
    let root = peer_logs("view-long-context");
    let source = source_with(&root, &ViewSettings::default());
    let ledger_json = || source.ledger.as_ref().map(Ledger::to_json);
    let ledger_before = ledger_json();
    let own = source.snapshot();

    let seen = source.snapshot_for(&source.peer_view(&viewer));

    assert!(within(today_session_usd(&seen), 9.0));
    assert_ne!(seen, own);
    assert_eq!(source.snapshot(), own);
    assert_eq!(ledger_json(), ledger_before);
    assert_eq!(source.provisional_days(), 0);
    assert_eq!(source.backfill_generation, 0);
}
