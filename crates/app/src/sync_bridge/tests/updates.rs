use std::path::PathBuf;

use magic_island_protocol::{MachineWish, Wishes};
use magic_island_ui_app::settings_window::MachinesControl;
use magic_island_ui_kit::update_hub::UpdateHub;
use magic_island_update::{UpdateFailure, UpdateNote, UpdateProgress, UpdateStep, Version};

use super::*;
use crate::sync_bridge::BridgeControl;
use crate::sync_bridge::updates::OwnProgram;

const NEXT: Version = Version {
    major: 99,
    minor: 0,
    patch: 0,
};

struct Installable;

impl OwnProgram for Installable {
    fn newest_version(&self) -> Version {
        NEXT
    }

    fn can_install(&self) -> bool {
        true
    }
}

struct NoteFile(PathBuf);

impl NoteFile {
    fn new(test: &str) -> NoteFile {
        let folder = format!("magic-island-updates-{test}-{}", std::process::id());
        NoteFile(std::env::temp_dir().join(folder))
    }

    fn path(&self) -> PathBuf {
        self.0.join("update.json")
    }
}

impl Drop for NoteFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn next_is(step: UpdateStep) -> UpdateProgress {
    UpdateProgress {
        version: NEXT,
        step,
    }
}

fn mac_and_desk() -> (TcpListener, Desk) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    (
        listener,
        Desk::switched_off(Arc::new(OnlyMac(Some(address)))),
    )
}

fn greeting(mac: &mut Mac) -> Hello {
    match mac.read() {
        Message::Hello(hello) => hello,
        other => panic!("not a hello: {other:?}"),
    }
}

#[test]
fn an_update_wish_is_left_for_the_updates_and_the_panel_gets_the_rest() {
    let desk = Desk::new();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    for wish in [
        MachineWish::Icon(MachineIcon::Cloud),
        MachineWish::Update(NEXT),
        MachineWish::Name("study".to_string()),
    ] {
        desk.hub_events.wanted("mac", wish);
    }
    let of_the_panel = Wishes {
        icon: Some(MachineIcon::Cloud),
        name: Some("study".to_string()),
        update: None,
    };
    assert_eq!(control.take_wishes(), of_the_panel);
    assert_eq!(desk.bridge.take_wanted_update(), Some(NEXT));
    assert_eq!(desk.bridge.take_wanted_update(), None);
}

#[test]
fn the_other_machine_hears_whether_this_program_installs_updates() {
    let (listener, desk) = mac_and_desk();
    let control = BridgeControl(Arc::clone(&desk.bridge));
    assert_eq!(control.newest_version(), own_version());
    assert!(desk.bridge.own_program.set(Box::new(Installable)).is_ok());
    assert_eq!(control.newest_version(), NEXT);
    desk.bridge.apply(&named(Some("pc")));
    let told = greeting(&mut Mac::dialled(listener));
    assert_eq!((told.app, told.takes_update), (Some(own_version()), true));
}

#[test]
fn every_step_is_told_and_told_again_by_each_new_hub() {
    let (listener, desk) = mac_and_desk();
    let downloading = Some(next_is(UpdateStep::Downloading));
    let installing = Some(next_is(UpdateStep::Installing));
    desk.bridge.own_update_changed(downloading);
    desk.bridge.apply(&named(Some("pc")));
    let mut mac = Mac::dialled(listener.try_clone().unwrap());
    assert_eq!(greeting(&mut mac).update, downloading);
    desk.bridge.own_update_changed(installing);
    assert_eq!(mac.read(), Message::UpdateState(installing));

    desk.bridge.apply(&named(Some("office")));
    let again = greeting(&mut Mac::dialled(listener));
    assert_eq!((again.name.as_str(), again.update), ("office", installing));
}

#[test]
fn a_failure_the_updates_know_from_the_last_start_is_told() {
    let file = NoteFile::new("failure");
    let failure = next_is(UpdateStep::Failed(UpdateFailure::DidNotStart));
    UpdateNote::in_file(Some(file.path()))
        .write(failure)
        .unwrap();
    let updates = UpdateHub::new().with_note(Some(file.path()));
    let (listener, desk) = mac_and_desk();
    desk.bridge.connect_updates(&updates);
    desk.bridge.apply(&named(Some("pc")));
    let told = greeting(&mut Mac::dialled(listener));
    assert_eq!(told.update, Some(failure));
    let control = BridgeControl(Arc::clone(&desk.bridge));
    assert_eq!(control.newest_version(), updates.newest());
}
