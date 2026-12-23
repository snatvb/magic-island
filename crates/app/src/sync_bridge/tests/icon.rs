use magic_island_protocol::LinkStatus;

use super::*;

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
fn a_machine_leaves_the_island_under_its_former_name() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(2, 2.0));
    desk.hub_events.left("mac");
    desk.newly_shown();
    desk.hub_events
        .joined("macbook", MachineIcon::Laptop, Some("mac"));
    assert_eq!(desk.newly_shown(), [own]);
}
