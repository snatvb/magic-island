use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use magic_island_domain::period::Period;
use magic_island_pricing::{CacheReads, ModelPrice, PriceOverride, PriceSettings, Tier};
use magic_island_protocol::ViewSettings;
use magic_island_settings::{
    AgentSwitches, IslandSpeedMode, ShareWindow, SpeedWindow, SpeedWindows,
};

use crate::{Message, MessageError};

const CHOICES: [&str; 6] = [
    "period",
    "island_window",
    "row_window",
    "speed_mode",
    "cache_reads",
    "share_window",
];

fn keys(keys: &[&str]) -> BTreeSet<String> {
    keys.iter().map(|key| key.to_string()).collect()
}

fn view_away_from_defaults() -> ViewSettings {
    let tiered = ModelPrice {
        input: 3.0,
        output: 15.0,
        cache_read: Some(0.3),
        cache_write_5m: Some(3.75),
        cache_write_1h: Some(6.0),
        long_context: Some(Box::new(Tier {
            above_prompt_tokens: 200_000,
            price: ModelPrice {
                input: 6.0,
                output: 22.5,
                ..ModelPrice::default()
            },
        })),
    };
    ViewSettings {
        period: Period::Days30,
        windows: SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::S15,
        },
        speed_shown: true,
        speed_mode: IslandSpeedMode::Combined,
        cache_reads: CacheReads::Skipped,
        share_window: ShareWindow::Week,
        agents: AgentSwitches {
            sessions_off: keys(&["codex", "agent-of-tomorrow"]),
            limits_off: keys(&["claude"]),
        },
        prices: PriceSettings {
            prices: BTreeMap::from([
                (
                    "tiered".to_string(),
                    PriceOverride::Custom {
                        price: tiered,
                        based_on: Some("base".to_string()),
                    },
                ),
                (
                    "linked".to_string(),
                    PriceOverride::Linked {
                        model: "tiered".to_string(),
                    },
                ),
            ]),
            groups: BTreeMap::from([(
                "group".to_string(),
                vec!["second".to_string(), "first".to_string()],
            )]),
        },
    }
}

fn json_away_from_defaults() -> Value {
    json!({
        "period": "30d",
        "island_window": "5s",
        "row_window": "15s",
        "speed_shown": true,
        "speed_mode": "combined",
        "cache_reads": "skipped",
        "share_window": "week",
        "agents": {
            "sessions_off": ["agent-of-tomorrow", "codex"],
            "limits_off": ["claude"],
        },
        "prices": {
            "tiered": {
                "input": 3.0,
                "output": 15.0,
                "cache_read": 0.3,
                "cache_write_5m": 3.75,
                "cache_write_1h": 6.0,
                "long_context": {"above_prompt_tokens": 200_000, "input": 6.0, "output": 22.5},
                "based_on": "base",
            },
            "linked": {"same_as": "tiered"},
        },
        "groups": {"group": ["second", "first"]},
    })
}

fn default_json() -> Value {
    json!({
        "period": "today",
        "island_window": "60s",
        "row_window": "5m",
        "speed_shown": false,
        "speed_mode": "throughput",
        "cache_reads": "counted",
        "share_window": "off",
    })
}

fn sent(view: &ViewSettings) -> Value {
    let line = Message::View(Box::new(view.clone())).to_line().unwrap();
    serde_json::from_str::<Value>(&line).unwrap()["view"].take()
}

fn read(view: &Value) -> Result<Message, MessageError> {
    Message::from_line(&json!({ "view": view }).to_string())
}

fn assert_unreadable(view: &Value) {
    let read = read(view);
    assert!(
        matches!(read, Err(MessageError::Unreadable(_))),
        "{view}: {read:?}"
    );
}

#[test]
fn every_view_setting_crosses_as_its_agreed_word() {
    let view = view_away_from_defaults();
    assert_eq!(sent(&view), json_away_from_defaults());
    assert_eq!(
        read(&json_away_from_defaults()).unwrap(),
        Message::View(Box::new(view))
    );
}

#[test]
fn a_default_view_leaves_its_empty_lists_out() {
    let view = ViewSettings::default();
    assert_eq!(sent(&view), default_json());
    assert_eq!(
        read(&default_json()).unwrap(),
        Message::View(Box::new(view))
    );
}

#[test]
fn one_empty_agent_list_is_left_out() {
    let mut view = ViewSettings::default();
    view.agents.limits_off = keys(&["claude"]);
    assert_eq!(sent(&view)["agents"], json!({"limits_off": ["claude"]}));
    assert_eq!(read(&sent(&view)).unwrap(), Message::View(Box::new(view)));
}

#[test]
fn an_unknown_or_missing_choice_is_unreadable() {
    for choice in CHOICES {
        let mut unknown = default_json();
        unknown[choice] = json!("90d");
        assert_unreadable(&unknown);

        let mut missing = default_json();
        missing.as_object_mut().unwrap().remove(choice).unwrap();
        assert_unreadable(&missing);
    }
}

#[test]
fn unknown_view_fields_are_ignored() {
    let mut view = default_json();
    view["theme"] = json!("dark");
    view["agents"] = json!({"names_off": ["claude"]});
    assert_eq!(read(&view).unwrap(), Message::View(Box::default()));
}
