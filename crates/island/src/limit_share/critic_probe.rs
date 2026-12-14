use crate::fixtures::{assistant, dollars, push, tz, utc};
use crate::limit_share::LimitShare;
use crate::*;
use chrono::TimeDelta;
use magic_island_domain::limits::{LimitKind, LimitWindow};
use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_domain::session::script::{Script, Step};
use magic_island_pricing::PriceSettings;
use magic_island_settings::ShareWindow;
use std::collections::BTreeMap;

const NOW: &str = "2026-12-02T12:00:00Z";
const WEEK_RESET: &str = "2026-12-05T14:00:00Z";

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

fn week_share(prices: &PriceTable, member: Session) -> Option<f64> {
    let limits = vec![window(LimitKind::SevenDay, Some(WEEK_RESET))];
    let by_provider = BTreeMap::from([(Provider::Claude, limits)]);
    let snapshot = build_snapshot(
        &[member],
        SnapshotInput {
            links: &[],
            prices,
            limits: SnapshotLimits {
                by_provider: &by_provider,
                rings_from: None,
                share_window: ShareWindow::Week,
            },
            now: utc(NOW),
            tz: &tz(0),
            windows: SpeedWindows::default(),
            period: Period::Today,
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    );
    let row = &snapshot.rows[0];
    let share: LimitShare = row.limit_share;
    share.week
}

#[test]
fn critic_limit_weight_maps_a_member_to_the_group_name() {
    let mut prices = prices();
    prices.set_price_settings(PriceSettings {
        groups: BTreeMap::from([("claude-fable-5-2".to_string(), vec!["my-fable".to_string()])]),
        ..Default::default()
    });
    let member = session("f", "my-fable", &[("2026-12-02T11:00:00Z", 1)]);
    assert!(
        week_share(&prices, member).is_some(),
        "a group member must weigh as its group name"
    );
}
