use std::sync::mpsc::TryRecvError;

use magic_island_protocol::{DataEvent, MachineWish};
use magic_island_settings::{SharedNews, SyncSettings};
use magic_island_sync::{PeerEvents, UsagePeriod, own_version};

use super::*;

use crate::limits::LimitsGate;
use crate::peers::{EngineEvents, hub_settings};

#[test]
fn the_icon_is_the_chosen_one_or_a_server() {
    let cases = [
        (None, MachineIcon::Server),
        (Some(MachineIcon::Cloud), MachineIcon::Cloud),
    ];
    for (icon, expected) in cases {
        let sync = SyncSettings {
            name: Some("mini".to_string()),
            icon,
            accept: vec!["mac".to_string()],
            ..SyncSettings::default()
        };
        let settings = hub_settings(&sync, false).unwrap();
        assert_eq!(settings.icon, expected);
        assert_eq!(settings.version, own_version());
        assert!(!settings.takes_update);
    }
}

#[test]
fn only_views_and_usage_wishes_reach_the_engine_and_only_a_view_asks_limits() {
    let (data_events, engine) = mpsc::channel();
    let (gate, wake) = LimitsGate::new();
    let (asked, wishes) = mpsc::channel();
    let events = EngineEvents {
        data_events,
        gate,
        wishes: asked,
    };

    events.joined("mac", MachineIcon::Laptop, Some("old-mac"));
    events.shared("mac", SharedNews::default());
    events.limits("mac", Vec::new());
    events.state("mac", foreign_state().into_snapshot());
    events.usage("mac", foreign_usage());
    events.wanted("mac", MachineWish::Icon(MachineIcon::Cloud));
    assert_eq!(wishes.try_recv().unwrap().peer, "mac");
    assert_eq!(engine.try_recv(), Err(TryRecvError::Empty));
    assert_eq!(wake.try_recv(), Err(TryRecvError::Empty), "no view yet");

    events.view("mac", ViewSettings::default());
    events.usage_wanted("mac", UsagePeriod::Days7);
    events.left("mac");
    let view = |view| DataEvent::PeerView {
        peer: "mac".to_string(),
        view,
    };
    let expected = [
        view(Some(Box::default())),
        DataEvent::PeerUsageRequested {
            peer: "mac".to_string(),
            period: UsagePeriod::Days7,
        },
        view(None),
    ];
    assert_eq!(engine.try_iter().collect::<Vec<_>>(), expected);
    assert_eq!(wake.try_iter().count(), 1);

    events.view("pc", ViewSettings::default());
    assert_eq!(wake.try_iter().count(), 1, "mac has left, pc is the first");
}
