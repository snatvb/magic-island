use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use magic_island_protocol::{MachineWish, Wishes};
use magic_island_settings::{Choice, SyncSettings};
use magic_island_sync::{Hub, HubTimings, Network};

use crate::peers::{AskedWish, CurrentHub, EngineEvents, hub_settings};
use crate::updates::ToldUpdates;

const GATHER_WISHES_FOR: Duration = Duration::from_millis(200);

pub(crate) struct Server {
    pub hub: Arc<CurrentHub>,
    pub events: Arc<EngineEvents>,
    pub wishes: Receiver<AskedWish>,
    pub sync: SyncSettings,
    pub updates: Option<ToldUpdates>,
    pub settings_file: Option<PathBuf>,
    pub network: Arc<dyn Network>,
    pub timings: HubTimings,
}

impl Server {
    pub fn start_links(&self) {
        self.events.new_hub_starts();
        let events = Arc::clone(&self.events);
        let network = Arc::clone(&self.network);
        self.tell_update();
        self.hub.get().start_on(events, network, self.timings);
    }

    pub fn stay(&mut self, exit_after: Option<Duration>) {
        let started = Instant::now();
        let time_left = || exit_after.map(|delay| delay.saturating_sub(started.elapsed()));
        while self.take_wishes_within(time_left()) {}
    }

    pub fn take_wishes_within(&mut self, time_left: Option<Duration>) -> bool {
        if time_left == Some(Duration::ZERO) {
            return false;
        }
        let updates = self.updates.as_ref();
        let until_look = updates.and_then(|updates| updates.time_to_look(Instant::now()));
        let first = match time_left.into_iter().chain(until_look).min() {
            Some(patience) => self.wishes.recv_timeout(patience),
            None => self.wishes.recv().map_err(RecvTimeoutError::from),
        };
        let goes_on = match first {
            Ok(first) => {
                let asked = self.with_the_next_ones(first);
                self.apply(asked);
                true
            }
            Err(RecvTimeoutError::Timeout) => until_look.is_some(),
            Err(RecvTimeoutError::Disconnected) => false,
        };
        if let Some(updates) = &mut self.updates {
            let hub = self.hub.get();
            updates.look(Instant::now(), &|told| hub.own_update(told));
            self.tell_update();
        }
        goes_on
    }

    fn with_the_next_ones(&self, first: AskedWish) -> Vec<AskedWish> {
        let mut asked = vec![first];
        let gathered_at = Instant::now() + GATHER_WISHES_FOR;
        let time_left = || gathered_at.saturating_duration_since(Instant::now());
        while let Ok(next) = self.wishes.recv_timeout(time_left()) {
            asked.push(next);
        }
        asked
    }

    fn tell_update(&self) {
        if let Some(updates) = &self.updates {
            self.hub.get().own_update(updates.told());
        }
    }

    fn apply(&mut self, asked: Vec<AskedWish>) {
        let before = self.sync.clone();
        let mut wishes = Wishes::default();
        for AskedWish { peer, wish } in asked {
            let shown = described(&wish);
            let takes_it = self.updates.is_some() && matches!(wish, MachineWish::Update(_));
            wishes.add(wish);
            let known = self.sync.clone();
            wishes.apply_to(&mut self.sync);
            if self.sync != known || takes_it {
                log_line!("{shown} (asked by {peer})");
            }
        }
        if self.sync != before {
            if let Some(file) = &self.settings_file
                && let Err(reason) = save(file, &wishes)
            {
                log_line!("not saved, it lasts until a restart: {reason}");
            }
            self.restart_links();
        }
        if let (Some(updates), Some(version)) = (&mut self.updates, wishes.update) {
            let hub = self.hub.get();
            updates.start(version, Instant::now(), &|told| hub.own_update(told));
        }
    }

    fn restart_links(&self) {
        let Ok(settings) = hub_settings(&self.sync, self.updates.is_some()) else {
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
