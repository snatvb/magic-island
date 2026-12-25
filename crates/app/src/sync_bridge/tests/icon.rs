use magic_island_protocol::{LinkStatus, MachineWish, WishRefusal, Wishes};
use magic_island_ui_app::settings_window::MachinesControl;

use super::*;
use crate::sync_bridge::BridgeControl;

fn with_icon(icon: Option<MachineIcon>) -> SyncSettings {
    SyncSettings {
        icon,
        ..named(Some("pc"))
    }
}

#[test]
fn machines_are_shown_with_the_icons_they_chose() {
    let desk = Desk::switched_off(Arc::new(OnlyMac(None)));
    desk.bridge.own_changed(running(1, 1.0));
    desk.bridge.apply(&with_icon(Some(MachineIcon::Cloud)));
    desk.hub_events.joined("mac", MachineIcon::Gamepad, None);
    desk.hub_events.state("mac", running(2, 2.0));
    let shown = desk.newly_shown().pop().unwrap();
    let icons: Vec<MachineIcon> = shown.machines.iter().map(|seen| seen.icon).collect();
    assert_eq!(icons, [MachineIcon::Cloud, MachineIcon::Gamepad]);
}

#[test]
fn another_icon_starts_the_link_again_and_the_usual_one_made_explicit_does_not() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    desk.bridge.apply(&with_icon(None));
    let mut mac = Mac::dialled(listener.try_clone().unwrap());
    assert_eq!(mac.read(), hello("pc"));
    desk.newly_sent();

    desk.bridge.apply(&with_icon(Some(usual_icon())));
    assert_eq!(desk.newly_sent(), []);

    desk.bridge.apply(&with_icon(Some(MachineIcon::Cloud)));
    let Message::Hello(again) = Mac::dialled(listener).read() else {
        panic!("not a hello");
    };
    assert_eq!(again.icon, MachineIcon::Cloud);
    let status = desk.bridge.status().unwrap();
    assert!(!matches!(
        status.machines[0].link,
        LinkStatus::Failed { .. }
    ));
}

#[test]
fn wishes_reach_the_other_machine_once_it_is_connected() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let desk = Desk::switched_off(Arc::new(OnlyMac(Some(address))));
    let control = BridgeControl(Arc::clone(&desk.bridge));
    let icon = |icon| control.want("mac", MachineWish::Icon(icon));
    assert_eq!(icon(MachineIcon::Home), Err(WishRefusal::NotReachable));
    desk.bridge.apply(&named(Some("pc")));
    let mut mac = Mac::dialled(listener);
    assert_eq!(mac.read(), hello("pc"));

    let deadline = Instant::now() + PATIENCE;
    let is_connected = || {
        let status = control.status().unwrap();
        matches!(status.machines[0].link, LinkStatus::Connected { .. })
    };
    while !is_connected() {
        assert!(Instant::now() < deadline, "never connected");
        thread::yield_now();
    }
    assert_eq!(icon(MachineIcon::Cloud), Ok(()));
    assert_eq!(mac.read(), Message::IconWanted(Some(MachineIcon::Cloud)));
    let name = |name: &str| control.want("mac", MachineWish::Name(name.to_string()));
    assert_eq!(name("PC"), Err(WishRefusal::Taken));
    assert_eq!(name("office"), Ok(()));
    let wanted = Message::NameWanted(Some("office".to_string()));
    assert_eq!(mac.read(), wanted);
}

#[test]
fn the_newest_wishes_of_other_machines_are_taken_once() {
    let desk = Desk::new();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    assert_eq!(control.take_wishes(), Wishes::default());
    for (peer, wish) in [
        ("mac", MachineWish::Icon(MachineIcon::Cloud)),
        ("mac", MachineWish::Name("study".to_string())),
        ("nas", MachineWish::Icon(MachineIcon::Home)),
        ("nas", MachineWish::Name("office".to_string())),
    ] {
        desk.hub_events.wanted(peer, wish);
    }
    let newest = Wishes {
        icon: Some(MachineIcon::Home),
        name: Some("office".to_string()),
        update: None,
    };
    assert_eq!(control.take_wishes(), newest);
    assert_eq!(control.take_wishes(), Wishes::default());
}

#[test]
fn a_machine_leaves_the_island_under_its_former_name() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(2, 2.0));
    desk.hub_events.left("mac");
    desk.newly_shown();
    desk.hub_events
        .joined("macbook", MachineIcon::Laptop, Some("mac"));
    assert_eq!(desk.newly_shown(), [own]);
}
