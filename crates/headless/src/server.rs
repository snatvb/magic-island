use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use magic_island_protocol::{MachineWish, Wishes};
use magic_island_settings::{Choice, SyncSettings};
use magic_island_sync::{Hub, HubTimings, Network};

use crate::peers::{AskedWish, CurrentHub, EngineEvents, hub_settings};

pub(crate) struct Server {
    pub hub: Arc<CurrentHub>,
    pub events: Arc<EngineEvents>,
    pub wishes: Receiver<AskedWish>,
    pub sync: SyncSettings,
    pub settings_file: Option<PathBuf>,
    pub network: Arc<dyn Network>,
    pub timings: HubTimings,
}

impl Server {
    pub fn start_links(&self) {
        self.events.new_hub_starts();
        let events = Arc::clone(&self.events);
        let network = Arc::clone(&self.network);
        self.hub.get().start_on(events, network, self.timings);
    }

    pub fn stay(&mut self, exit_after: Option<Duration>) {
        let started = Instant::now();
        let time_left = || exit_after.map(|delay| delay.saturating_sub(started.elapsed()));
        while self.take_wishes_within(time_left()) {}
    }

    pub fn take_wishes_within(&mut self, time_left: Option<Duration>) -> bool {
        let first = match time_left {
            Some(Duration::ZERO) => None,
            Some(time_left) => self.wishes.recv_timeout(time_left).ok(),
            None => self.wishes.recv().ok(),
        };
        let Some(first) = first else {
            return false;
        };
        let mut asked = vec![first];
        asked.extend(self.wishes.try_iter());
        self.apply(asked);
        true
    }

    fn apply(&mut self, asked: Vec<AskedWish>) {
        let before = self.sync.clone();
        let mut wishes = Wishes::default();
        for AskedWish { peer, wish } in asked {
            let shown = described(&wish);
            wishes.add(wish);
            let known = self.sync.clone();
            wishes.apply_to(&mut self.sync);
            if self.sync != known {
                log_line!("{shown} (asked by {peer})");
            }
        }
        if self.sync == before {
            return;
        }
        if let Some(file) = &self.settings_file
            && let Err(reason) = save(file, &wishes)
        {
            log_line!("not saved, it lasts until a restart: {reason}");
        }
        self.restart_links();
    }

    fn restart_links(&self) {
        let Ok(settings) = hub_settings(&self.sync) else {
            return;
        };
        let old = self.hub.get();
        if *old.settings() == settings {
            return;
        }
        old.stop();
        self.hub.replace(Hub::new(settings));
        self.start_links();
    }
}

fn described(wish: &MachineWish) -> String {
    match wish {
        MachineWish::Icon(icon) => format!("icon: {}", icon.word()),
        MachineWish::Name(name) => format!("name: {name}"),
        MachineWish::Update(version) => format!("update: {version}"),
    }
}

fn save(file: &Path, wishes: &Wishes) -> Result<(), String> {
    if matches!(file.try_exists(), Ok(false)) {
        return Err(format!("there is no {}", file.display()));
    }
    let loaded = magic_island_store::load_settings(Some(file));
    if let Some(unreadable) = loaded.warning {
        return Err(unreadable.replace(magic_island_store::USING_DEFAULTS, ""));
    }
    let mut sync = loaded.settings.sync;
    wishes.apply_to(&mut sync);
    magic_island_store::save_sync(file, &sync)
        .map_err(|error| format!("settings {}: {error}", file.display()))
}
