use magic_island_domain::session::{AnswerRecord, Lane, Session, SessionEvent};
use magic_island_island::usage::{UsageParts, usage_report};
use magic_island_ledger::{Ledger, Memory};
use magic_island_pricing::{PriceTable, Speed, TokenUsage};
use magic_island_sync::UsagePeriod;
use magic_island_ui_app::usage_window::MachinesLink;

use super::*;
use crate::sync_bridge::BridgeControl;

const TITLE: &str = "Rework secret-title";
const FOLDER: &str = "secret-folder";
const SESSION_ID: &str = "5f0c1e2d-7ab1-4c55-9e0a-2f6d1b8a9c3e";

fn titled_session(at: DateTime<Utc>) -> Session {
    let mut session = Session::new(Provider::Claude, SESSION_ID.to_string());
    session.apply_events([
        SessionEvent::Cwd(format!("C:/work/{FOLDER}")),
        SessionEvent::Title {
            lane: Lane::Main,
            title: TITLE.to_string(),
        },
        SessionEvent::Answer(AnswerRecord {
            lane: Lane::Main,
            key: "msg_1".to_string(),
            at,
            model: "claude-opus-5-5".to_string(),
            speed: Speed::Standard,
            usage: TokenUsage {
                input: 1_000_000,
                ..TokenUsage::default()
            },
            reported_cost: None,
            started: None,
            completed: None,
        }),
    ]);
    session
}

fn day_of_work() -> UsageParts {
    let now = local(22, 12, 0);
    let session = titled_session(now - chrono::TimeDelta::minutes(5));
    assert_eq!(session.title(), Some(TITLE));
    let prices = PriceTable::embedded();
    let ledger = Ledger::new(prices.tiers(), Vec::new());
    let memory = Memory {
        since: local(20, 0, 0),
        whole: true,
    };
    let period = UsagePeriod::Hours24;
    usage_report(
        [&session].into_iter(),
        &ledger,
        &prices,
        memory,
        period,
        now,
        &Local,
    )
    .parts()
}

#[test]
fn a_report_names_agents_and_models_but_no_session_title_or_folder() {
    let line = Message::Usage(Box::new(day_of_work())).to_line().unwrap();
    assert!(line.contains(r#""provider":"claude""#), "{line}");
    assert!(line.contains(r#""label":"#), "{line}");
    for private in [
        TITLE,
        "secret-title",
        FOLDER,
        SESSION_ID,
        "5f0c1e2d",
        "msg_1",
    ] {
        assert!(!line.contains(private), "{private}: {line}");
    }
}

#[test]
fn the_usage_page_asks_the_connected_machine_and_nobody_without_sync() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    let control = BridgeControl(Arc::clone(&desk.bridge));
    MachinesLink::ask_usage(&control, UsagePeriod::Days7);
    assert_eq!(MachinesLink::status(&control), None);
    desk.bridge.apply(&named(Some("pc")));
    desk.bridge.peer_output().own_view(ViewSettings::default());
    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));
    assert_eq!(mac.read(), Message::View(Box::default()));

    MachinesLink::ask_usage(&control, UsagePeriod::Days30);
    assert_eq!(mac.read(), Message::UsageWanted(UsagePeriod::Days30));
}

#[test]
fn a_wish_of_a_machine_goes_to_the_engine() {
    let desk = Desk::new();
    desk.hub_events.usage_wanted("mac", UsagePeriod::Days30);
    let expected = DataEvent::PeerUsageRequested {
        peer: "mac".to_string(),
        period: UsagePeriod::Days30,
    };
    assert_eq!(desk.newly_sent(), [expected]);
}

#[test]
fn a_received_report_is_handed_over_and_draws_nothing() {
    let desk = Desk::new();
    desk.hub_events.usage("mac", day_of_work());
    let (sender, arrived) = mpsc::channel();
    desk.bridge.connect_usage(move |peer, parts| {
        let _ = sender.send((peer.to_string(), parts));
    });
    desk.hub_events.usage("mac", day_of_work());
    let heard: Vec<(String, UsageParts)> = arrived.try_iter().collect();
    assert_eq!(heard, [("mac".to_string(), day_of_work())]);
    assert_eq!(desk.newly_shown(), []);
}

#[test]
fn a_report_reaches_the_connected_machine_and_nobody_without_sync() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    let mut output = desk.bridge.peer_output();
    output.usage("mac", &day_of_work());
    desk.bridge.apply(&named(Some("pc")));
    output.own_view(ViewSettings::default());
    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));
    assert_eq!(mac.read(), Message::View(Box::default()));

    let mut parts = day_of_work();
    parts.models.clear();
    parts.points.clear();
    output.usage("mac", &parts);
    assert_eq!(mac.read(), Message::Usage(Box::new(parts)));
}
