use std::collections::BTreeMap;

use crate::fixtures::{OPUS, assistant, dollars, push, tz, utc};
use crate::*;
use chrono::TimeDelta;
use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::Period;
use magic_island_domain::session::script::{Script, Step};
use magic_island_pricing::{ModelPrice, PriceOverride, PriceSettings};
use magic_island_settings::ShareWindow;

const FABLE: &str = "claude-fable-5-2";
const NOW: &str = "2026-12-02T12:00:00Z";

fn prices() -> PriceTable {
    PriceTable::from_json(
        r#"{"models":{"claude-opus-5-5":{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0},"claude-fable-5-2":{"input":2.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{"opus":"claude-opus-5-5","fable":"claude-fable-5-2"}}"#,
    )
    .expect("valid price table")
}

fn session(id: &str, model: &str, answers: &[(&str, u64)]) -> Session {
    let mut session = Session::new(Provider::Claude, id.to_string());
    let mut script = Script::default();
    for (index, (at, usd)) in answers.iter().enumerate() {
        let at = utc(at);
        let key = format!("msg_{index}");
        push(
            &mut session,
            &mut script,
            [
                Step::Prompt {
                    at: at - TimeDelta::seconds(1),
                },
                assistant(at, &key, model, true, dollars(*usd)),
            ],
        );
    }
    session
}

fn window(kind: LimitKind, resets_at: Option<&str>) -> LimitWindow {
    LimitWindow {
        window_minutes: kind.minutes(),
        kind,
        used_percent: 50.0,
        resets_at: resets_at.map(utc),
    }
}

enum Context {
    Full,
    MemorySince(&'static str),
    SharesOff,
}

impl Context {
    fn memory(&self) -> Memory {
        match self {
            Context::MemorySince(since) => Memory {
                since: utc(since),
                whole: false,
            },
            Context::Full | Context::SharesOff => Memory::empty(),
        }
    }

    fn share_window(&self) -> ShareWindow {
        match self {
            Context::SharesOff => ShareWindow::Off,
            Context::Full | Context::MemorySince(_) => ShareWindow::Week,
        }
    }
}

fn shares(limits: Vec<LimitWindow>, context: &Context) -> Vec<(String, LimitShare)> {
    let sessions = [
        session(
            "opus",
            OPUS,
            &[("2026-12-02T08:00:00Z", 10), ("2026-12-02T11:00:00Z", 1)],
        ),
        session("fable", FABLE, &[("2026-12-02T11:00:00Z", 1)]),
    ];
    row_shares(&sessions, &prices(), limits, context)
}

fn row_shares(
    sessions: &[Session],
    prices: &PriceTable,
    limits: Vec<LimitWindow>,
    context: &Context,
) -> Vec<(String, LimitShare)> {
    snapshot_rows(sessions, prices, limits, context)
        .into_iter()
        .map(|row| (row.id, row.limit_share))
        .collect()
}

fn snapshot_rows(
    sessions: &[Session],
    prices: &PriceTable,
    limits: Vec<LimitWindow>,
    context: &Context,
) -> Vec<SessionRow> {
    let by_provider = BTreeMap::from([(Provider::Claude, limits)]);
    let snapshot = build_snapshot(
        sessions,
        SnapshotInput {
            links: &[],
            prices,
            limits: SnapshotLimits {
                by_provider: &by_provider,
                rings_from: None,
                share_window: context.share_window(),
                ..Default::default()
            },
            now: utc(NOW),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::Today,
            ledger: None,
            memory: context.memory(),
            cache_reads: CacheReads::default(),
        },
    );
    let mut rows = snapshot.rows;
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    rows
}

fn close(actual: Option<f64>, expected: Option<f64>) -> bool {
    match (actual, expected) {
        (Some(actual), Some(expected)) => (actual - expected).abs() < 1e-9,
        (None, None) => true,
        _ => false,
    }
}

const FIVE_HOUR_RESET: &str = "2026-12-02T14:00:00Z";
const WEEK_RESET: &str = "2026-12-05T14:00:00Z";

#[test]
fn a_thread_gets_its_whole_spend_in_units_of_each_limit_window() {
    let both = || {
        vec![
            window(LimitKind::FiveHour, Some(FIVE_HOUR_RESET)),
            window(LimitKind::SevenDay, Some(WEEK_RESET)),
        ]
    };
    let cases = [
        (
            "fable counts as opus times four, a thread counts its spend before the window and passes 100%",
            both(),
            Context::Full,
            [Some(40.0 / 3.0), Some(110.0 / 3.0)],
            [Some(40.0), Some(110.0)],
        ),
        (
            "no five-hour window",
            vec![window(LimitKind::SevenDay, Some(WEEK_RESET))],
            Context::Full,
            [Some(40.0 / 3.0), Some(110.0 / 3.0)],
            [None, None],
        ),
        (
            "windows without a reset time",
            vec![
                window(LimitKind::FiveHour, None),
                window(LimitKind::SevenDay, None),
            ],
            Context::Full,
            [None, None],
            [None, None],
        ),
        (
            "nothing spent inside the five-hour window",
            vec![window(LimitKind::FiveHour, Some("2026-12-02T16:30:00Z"))],
            Context::Full,
            [None, None],
            [None, None],
        ),
        (
            "memory starts after the week window opened",
            both(),
            Context::MemorySince("2026-12-02T00:00:00Z"),
            [None, None],
            [Some(40.0), Some(110.0)],
        ),
        (
            "the share setting is off",
            both(),
            Context::SharesOff,
            [None, None],
            [None, None],
        ),
    ];
    for (name, limits, context, week, five_hour) in cases {
        let rows = shares(limits, &context);
        let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, ["fable", "opus"], "{name}");
        for ((_, actual), (week, five_hour)) in rows.iter().zip(week.into_iter().zip(five_hour)) {
            assert!(close(actual.week, week), "{name}: week {actual:?}");
            assert!(close(actual.five_hour, five_hour), "{name}: 5 h {actual:?}");
        }
    }
}

#[test]
fn a_group_member_weighs_as_its_group_family() {
    let mut prices = prices();
    prices.set_price_settings(PriceSettings {
        groups: BTreeMap::from([(FABLE.to_string(), vec!["my-model".to_string()])]),
        ..Default::default()
    });
    let sessions = [
        session("opus", OPUS, &[("2026-12-02T11:00:00Z", 1)]),
        session("member", "my-model", &[("2026-12-02T11:00:00Z", 1)]),
    ];
    let rows = row_shares(
        &sessions,
        &prices,
        vec![window(LimitKind::SevenDay, Some(WEEK_RESET))],
        &Context::Full,
    );
    let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["member", "opus"]);
    assert!(close(rows[0].1.week, Some(40.0)), "{:?}", rows[0]);
    assert!(close(rows[1].1.week, Some(10.0)), "{:?}", rows[1]);
}

fn prices_with_user_opus() -> PriceTable {
    let mut prices = prices();
    prices.set_price_settings(PriceSettings {
        prices: BTreeMap::from([(
            OPUS.to_string(),
            PriceOverride::from(ModelPrice {
                input: 3.0,
                ..ModelPrice::default()
            }),
        )]),
        ..Default::default()
    });
    prices
}

#[test]
fn fable_weighs_by_the_users_price_of_the_model_it_is_priced_as() {
    let sessions = [
        session(
            "opus",
            OPUS,
            &[("2026-12-02T08:00:00Z", 10), ("2026-12-02T11:00:00Z", 1)],
        ),
        session("fable", FABLE, &[("2026-12-02T11:00:00Z", 1)]),
    ];
    let rows = row_shares(
        &sessions,
        &prices_with_user_opus(),
        vec![window(LimitKind::SevenDay, Some(WEEK_RESET))],
        &Context::Full,
    );
    let ids: Vec<&str> = rows.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["fable", "opus"]);
    let fable_units = 4.0 * 3.0;
    let opus_units = 11.0 * 3.0;
    let total_units = fable_units + opus_units;
    assert!(
        close(rows[0].1.week, Some(50.0 * fable_units / total_units)),
        "{:?}",
        rows[0]
    );
    assert!(
        close(rows[1].1.week, Some(50.0 * opus_units / total_units)),
        "{:?}",
        rows[1]
    );
}

#[test]
fn a_users_price_sets_the_plain_cost_of_a_row() {
    let sessions = [session(
        "opus",
        OPUS,
        &[("2026-12-02T08:00:00Z", 10), ("2026-12-02T11:00:00Z", 1)],
    )];
    let rows = snapshot_rows(
        &sessions,
        &prices_with_user_opus(),
        vec![window(LimitKind::SevenDay, Some(WEEK_RESET))],
        &Context::Full,
    );
    assert_eq!(rows.len(), 1);
    assert!(
        close(Some(rows[0].cost_usd), Some(3.0 * 11.0)),
        "{}",
        rows[0].cost_usd
    );
}
