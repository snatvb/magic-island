use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use chrono::Local;

use magic_island_engine::PeerOutput;
use magic_island_island::IslandSnapshot;
use magic_island_protocol::{Clock, DataEvent, ViewSettings};
use magic_island_settings::SyncSettings;
use magic_island_sync::{Hub, HubSettings, Moment, PeerEvents, Viewer, is_machine_name};

#[cfg(test)]
mod tests;

pub(crate) type Show = Arc<dyn Fn(IslandSnapshot) + Send + Sync>;

type Stopwatch = Box<dyn Fn() -> Instant + Send>;

pub(crate) struct SyncBridge {
    hub: Hub,
    screen: Mutex<Screen>,
}

struct Screen {
    viewer: Viewer,
    panel_open: bool,
    clock: Clock,
    stopwatch: Stopwatch,
    show: Show,
}

impl Screen {
    fn moment(&self) -> Moment {
        Moment {
            instant: (self.stopwatch)(),
            today: (self.clock)().with_timezone(&Local).date_naive(),
        }
    }
}

impl SyncBridge {
    pub(crate) fn from_settings(
        sync: &SyncSettings,
        clock: Clock,
        show: Show,
    ) -> Option<Arc<SyncBridge>> {
        SyncBridge::with_stopwatch(sync, clock, Box::new(Instant::now), show)
    }

    fn with_stopwatch(
        sync: &SyncSettings,
        clock: Clock,
        stopwatch: Stopwatch,
        show: Show,
    ) -> Option<Arc<SyncBridge>> {
        if sync.is_empty() {
            return None;
        }
        let Some(name) = sync.name.as_ref().filter(|name| is_machine_name(name)) else {
            log_line!("sync: off, set a name in [sync]");
            return None;
        };
        let hub = Hub::new(hub_settings(name, sync));
        let screen = Mutex::new(Screen {
            viewer: Viewer::default(),
            panel_open: false,
            clock,
            stopwatch,
            show,
        });
        Some(Arc::new(SyncBridge { hub, screen }))
    }

    pub(crate) fn peer_output(&self) -> Box<dyn PeerOutput> {
        Box::new(HubOutput(self.hub.clone()))
    }

    pub(crate) fn start(self: &Arc<Self>, data_events: Sender<DataEvent>) {
        self.hub.start(Arc::new(HubEvents {
            bridge: Arc::clone(self),
            data_events,
        }));
    }

    pub(crate) fn own_changed(&self, snapshot: IslandSnapshot) {
        self.redraw(|screen, now| Some(screen.viewer.own_changed(snapshot, now)));
    }

    pub(crate) fn tick(&self, panel_open: bool) {
        self.redraw(|screen, now| {
            if screen.panel_open == panel_open {
                return None;
            }
            screen.panel_open = panel_open;
            screen.viewer.panel_opened(panel_open, now)
        });
        self.redraw(|screen, now| screen.viewer.tick(now));
    }

    fn redraw(&self, change: impl FnOnce(&mut Screen, Moment) -> Option<IslandSnapshot>) {
        let mut screen = self.screen.lock().unwrap_or_else(PoisonError::into_inner);
        let now = screen.moment();
        if let Some(snapshot) = change(&mut screen, now) {
            (screen.show)(snapshot);
        }
    }
}

fn hub_settings(name: &str, sync: &SyncSettings) -> HubSettings {
    HubSettings {
        name: name.to_string(),
        port: sync.port(),
        connect: sync.connect.clone(),
        accept: sync.accept.clone(),
    }
}

struct HubOutput(Hub);

impl PeerOutput for HubOutput {
    fn own_view(&mut self, view: ViewSettings) {
        self.0.own_view(view);
    }

    fn state(&mut self, peer: &str, snapshot: &IslandSnapshot) {
        self.0.state(peer, snapshot);
    }
}

struct HubEvents {
    bridge: Arc<SyncBridge>,
    data_events: Sender<DataEvent>,
}

impl HubEvents {
    fn send_view(&self, peer: &str, view: Option<ViewSettings>) {
        let _ = self.data_events.send(DataEvent::PeerView {
            peer: peer.to_string(),
            view: view.map(Box::new),
        });
    }
}

impl PeerEvents for HubEvents {
    fn view(&self, peer: &str, view: ViewSettings) {
        self.send_view(peer, Some(view));
    }

    fn state(&self, peer: &str, snapshot: IslandSnapshot) {
        self.bridge
            .redraw(|screen, now| screen.viewer.peer_changed(peer, snapshot, now));
    }

    fn left(&self, peer: &str) {
        self.send_view(peer, None);
        self.bridge
            .redraw(|screen, now| screen.viewer.peer_left(peer, now));
    }
}
