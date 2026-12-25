use magic_island_protocol::{DataEvent, MachineWish};
use magic_island_settings::SyncSettings;
use magic_island_sync::{Hub, PeerEvents, own_version};

use super::*;

use crate::limits::LimitsGate;
use crate::peers::{CurrentHub, EngineEvents, hub_settings};
use crate::server::Server;
use crate::start;
use crate::updates::ToldUpdates;

mod update;

fn name(name: &str) -> MachineWish {
    MachineWish::Name(name.to_string())
}

fn settings_text(sync: &str) -> String {
    format!("zebra = 1\n\n[sync]\nname = \"mini\"\nport = {PORT}\naccept = [\"mac\"]\n{sync}")
}

fn greets_again(network: &LocalNetwork) -> Machine {
    wait_for("a greeting of the new links", || {
        let stream = TcpStream::connect(network.own).ok()?;
        greeted(stream, "caller").ok().map(Machine::over)
    })
}

struct Desk {
    folder: Folder,
    network: Arc<LocalNetwork>,
    server: Server,
    engine: Receiver<DataEvent>,
    woken: Receiver<()>,
}

impl Desk {
    fn new() -> Desk {
        Desk::with(None)
    }

    fn with(updates: Option<ToldUpdates>) -> Desk {
        let folder = Folder::new();
        fs::write(folder.settings_file(), settings_text("")).unwrap();
        let loaded = magic_island_store::load_settings(Some(&folder.settings_file()));
        let sync = loaded.settings.sync;
        let network = LocalNetwork::new();
        let (data_events, engine) = mpsc::channel();
        let (gate, woken) = LimitsGate::new();
        let (asked, wishes) = mpsc::channel();
        let server = Server {
            hub: CurrentHub::new(Hub::new(hub_settings(&sync, updates.is_some()).unwrap())),
            events: Arc::new(EngineEvents {
                data_events,
                gate,
                wishes: asked,
            }),
            wishes,
            sync,
            updates,
            settings_file: Some(folder.settings_file()),
            network: Arc::clone(&network) as Arc<dyn Network>,
            timings: TIMINGS,
        };
        server.start_links();
        Desk {
            folder,
            network,
            server,
            engine,
            woken,
        }
    }

    fn takes(&mut self, asked: &[(&str, MachineWish)]) {
        for (peer, wish) in asked {
            self.server.events.wanted(peer, wish.clone());
        }
        assert!(self.server.take_wishes_within(Some(PATIENCE)));
    }

    fn file(&self) -> String {
        fs::read_to_string(self.folder.settings_file()).unwrap()
    }

    fn stored(&self) -> SyncSettings {
        let file = self.folder.settings_file();
        magic_island_store::load_settings(Some(&file)).settings.sync
    }

    fn restarts(&self) -> usize {
        let restarted = |event: &DataEvent| *event == DataEvent::PeersWanted(true);
        self.engine.try_iter().filter(restarted).count()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.server.hub.stop();
    }
}

#[test]
fn a_linked_machine_names_the_server_and_its_other_settings_stay() {
    log_text();
    let folder = Folder::with_two_sessions();
    let network = LocalNetwork::new();
    let options = folder.options(&settings_text(""), &["--no-limits"]);
    let own_network = Arc::clone(&network) as Arc<dyn Network>;
    let mut running = start(&options, None, own_network, TIMINGS).unwrap();
    let machine = Machine::greet(network.stream_to_the_island(), "naming-mac");
    assert_eq!(machine.name_of_the_island, "mini");

    let by_hand = settings_text("").replace("[\"mac\"]", "[\"mac\", \"by-hand\"]");
    fs::write(folder.settings_file(), by_hand).unwrap();
    machine.outbox.want(name(" mini-pc "));
    assert!(running.server.take_wishes_within(Some(PATIENCE)));

    let text = fs::read_to_string(folder.settings_file()).unwrap();
    let stored = magic_island_store::load_settings(Some(&folder.settings_file()));
    let expected = SyncSettings {
        name: Some("mini-pc".to_string()),
        port: Some(PORT),
        accept: vec!["mac".to_string(), "by-hand".to_string()],
        ..SyncSettings::default()
    };
    assert_eq!(stored.settings.sync, expected);
    assert!(text.contains("zebra = 1"), "{text}");
    assert!(log_text().contains("name: mini-pc (asked by naming-mac)"));

    let machine = greets_again(&network).views(Period::Today);
    assert_eq!(machine.name_of_the_island, "mini-pc");
    assert_eq!(titles(&machine.state()), [TODAY_TITLE]);
    running.server.hub.stop();
}

#[test]
fn the_last_of_two_askers_wins_and_the_links_restart_once() {
    log_text();
    let mut desk = Desk::new();
    assert_eq!(desk.restarts(), 1);
    desk.takes(&[
        ("asker-one", name("first")),
        ("asker-one", MachineWish::Icon(MachineIcon::Cloud)),
        ("asker-two", name("second")),
    ]);
    assert_eq!(desk.restarts(), 1);
    let stored = desk.stored();
    assert_eq!(stored.name.as_deref(), Some("second"));
    assert_eq!(stored.icon, Some(MachineIcon::Cloud));
    let machine = greets_again(&desk.network);
    assert_eq!(machine.name_of_the_island, "second");
    assert_eq!(machine.icon_of_the_island, MachineIcon::Cloud);
    let log = log_text();
    for line in [
        "name: first (asked by asker-one)",
        "icon: cloud (asked by asker-one)",
        "name: second (asked by asker-two)",
    ] {
        assert_eq!(log.matches(line).count(), 1, "{line}: {log}");
    }
}

#[test]
fn a_wish_for_the_icon_alone_keeps_the_name() {
    let mut desk = Desk::new();
    desk.takes(&[("mac", MachineWish::Icon(MachineIcon::Cloud))]);
    let stored = desk.stored();
    assert_eq!(stored.name.as_deref(), Some("mini"));
    assert_eq!(stored.icon, Some(MachineIcon::Cloud));
    let machine = greets_again(&desk.network);
    assert_eq!(machine.name_of_the_island, "mini");
    assert_eq!(machine.icon_of_the_island, MachineIcon::Cloud);
}

#[test]
fn what_the_server_already_has_is_not_saved_and_only_a_new_look_restarts_the_links() {
    let mut desk = Desk::new();
    let before = settings_text("# by hand\n");
    fs::write(desk.folder.settings_file(), &before).unwrap();
    desk.restarts();
    for (wish, is_saved, restarts) in [
        (name("mini"), false, 0),
        (MachineWish::Icon(MachineIcon::Server), true, 0),
        (MachineWish::Update(own_version()), false, 0),
        (name("Mini"), true, 1),
    ] {
        fs::write(desk.folder.settings_file(), &before).unwrap();
        desk.takes(&[("mac", wish.clone())]);
        assert_eq!(desk.file() != before, is_saved, "{wish:?}");
        assert_eq!(desk.restarts(), restarts, "{wish:?}");
    }
    assert_eq!(greets_again(&desk.network).name_of_the_island, "Mini");
}

#[test]
fn a_wish_that_comes_while_the_links_restart_is_not_lost() {
    let mut desk = Desk::new();
    let machine = greets_again(&desk.network);
    let events = Arc::clone(&desk.server.events);
    let late = Box::new(move || events.wanted("mac", name("late")));
    *desk.network.before_it_listens.lock().unwrap() = Some(late);
    desk.takes(&[("mac", name("early"))]);
    desk.takes(&[]);
    assert_eq!(desk.stored().name.as_deref(), Some("late"));
    drop(machine);
    assert_eq!(greets_again(&desk.network).name_of_the_island, "late");
}

#[test]
fn a_file_that_cannot_be_saved_stays_as_it_is_and_the_new_name_works_until_a_restart() {
    log_text();
    let read_only = |file: &Path, on: bool| {
        let mut permissions = fs::metadata(file).unwrap().permissions();
        permissions.set_readonly(on);
        fs::set_permissions(file, permissions).unwrap();
    };
    for (new_name, text, is_read_only, reason) in [
        ("unreadable", Some("[[["), false, "settings.toml is invalid"),
        ("unwritable", Some("zebra = 2"), true, "is read-only"),
        ("fileless", None, false, "there is no"),
    ] {
        let mut desk = Desk::new();
        let file = desk.folder.settings_file();
        match text {
            Some(text) => fs::write(&file, text).unwrap(),
            None => fs::remove_file(&file).unwrap(),
        }
        if is_read_only {
            read_only(&file, true);
        }
        desk.takes(&[("mac", name(new_name))]);
        assert_eq!(fs::read_to_string(&file).ok().as_deref(), text);
        if is_read_only {
            read_only(&file, false);
        }
        assert_eq!(greets_again(&desk.network).name_of_the_island, new_name);
        let file = file.display().to_string();
        let log = log_text();
        let lines: Vec<&str> = log.lines().filter(|line| line.contains(&file)).collect();
        assert_eq!(lines.len(), 1, "{log}");
        assert!(lines[0].contains("not saved, it lasts until a restart: "));
        assert!(lines[0].contains(reason) && !lines[0].contains("using defaults"));
    }
}

#[test]
fn without_a_settings_file_the_new_name_lives_in_memory_only() {
    let mut desk = Desk::new();
    desk.server.settings_file = None;
    let before = desk.file();
    desk.takes(&[("mac", name("office"))]);
    assert_eq!(desk.file(), before);
    assert_eq!(greets_again(&desk.network).name_of_the_island, "office");
}

#[test]
fn a_restart_forgets_the_machines_of_the_old_links() {
    let mut desk = Desk::new();
    desk.server.events.view("mac", ViewSettings::default());
    desk.server.events.view("pc", ViewSettings::default());
    assert_eq!(desk.woken.try_iter().count(), 1);
    desk.engine.try_iter().for_each(drop);

    desk.takes(&[("mac", name("office"))]);
    let told: Vec<DataEvent> = desk.engine.try_iter().collect();
    assert_eq!(told, [DataEvent::PeersWanted(true)]);
    desk.server.events.view("pc", ViewSettings::default());
    assert_eq!(desk.woken.try_iter().count(), 1, "pc is the first again");
}

#[test]
fn the_end_of_the_run_does_not_wait_for_wishes_and_is_not_put_off_by_them() {
    let mut desk = Desk::new();
    desk.server.stay(Some(POLL));
    desk.server.events.wanted("mac", name("office"));
    desk.server.stay(Some(Duration::ZERO));
    assert_eq!(desk.stored().name.as_deref(), Some("mini"));
}
