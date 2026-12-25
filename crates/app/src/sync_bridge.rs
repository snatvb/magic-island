use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use chrono::Local;

use magic_island_engine::PeerOutput;
use magic_island_island::usage::UsageParts;
use magic_island_island::{IslandSnapshot, MachineLimits};
use magic_island_protocol::{
    Clock, DataEvent, HubStatus, MachineWish, SpeedWindowSwitches, ViewSettings, WishRefusal,
    Wishes,
};
use magic_island_settings::{MachineIcon, SharedNews, SyncSettings};
use magic_island_sync::{
    Counted, Hub, HubSettings, HubTimings, Moment, Network, PeerEvents, Tailnet, UsagePeriod,
    Viewer, own_version,
};
use magic_island_ui_app::settings_window::MachinesControl;
use magic_island_ui_app::usage_window::MachinesLink;
use magic_island_update::{UpdateProgress, Version};

use copies::Copies;
use updates::OwnProgram;

mod copies;
mod share_control;
#[cfg(test)]
mod tests;
mod updates;

pub(crate) type Show = Arc<dyn Fn(IslandSnapshot) + Send + Sync>;
pub(crate) type Latest = Arc<Mutex<Option<IslandSnapshot>>>;

type PeerUsage = Box<dyn Fn(&str, UsageParts) + Send + Sync>;
type Stopwatch = Box<dyn Fn() -> Instant + Send>;

pub(crate) struct SyncBridge {
    hub: Mutex<Option<Hub>>,
    screen: Mutex<Screen>,
    copies: Mutex<Copies>,
    wishes: Mutex<Wishes>,
    own_update: Mutex<Option<UpdateProgress>>,
    own_program: OnceLock<Box<dyn OwnProgram>>,
    book_file: OnceLock<PathBuf>,
    data_events: OnceLock<Sender<DataEvent>>,
    peer_usage: OnceLock<PeerUsage>,
    network: Arc<dyn Network>,
    timings: HubTimings,
}

struct Screen {
    viewer: Option<Viewer>,
    latest: Latest,
    panel_open: bool,
    switches: SpeedWindowSwitches,
    clock: Clock,
    stopwatch: Stopwatch,
    show: Show,
}

impl Screen {
    fn moment(&self) -> Moment {
        let utc = (self.clock)();
        Moment {
            instant: (self.stopwatch)(),
            utc,
            today: utc.with_timezone(&Local).date_naive(),
        }
    }

    fn show_only_own(&mut self) {
        if let Some(own) = self.viewer.take().and_then(Viewer::into_own) {
            (self.show)(own);
        }
    }

    fn counted(&self) -> Counted {
        Counted::chosen(self.switches.choices())
    }

    fn expect_machines(&mut self, own: &HubSettings) {
        let mut viewer = Viewer::new(&own.name, own.icon, self.counted());
        let own = lock(&self.latest).clone();
        let now = self.moment();
        viewer.switch_agents(self.switches.agents());
        viewer.panel_opened(self.panel_open, now);
        if let Some(own) = own {
            viewer.own_changed(own, now);
        }
        self.viewer = Some(viewer);
    }

    fn own_changed(&mut self, snapshot: IslandSnapshot) {
        if self.viewer.is_none() {
            (self.show)(snapshot);
            return;
        }
        self.redraw(|viewer, now| Some(viewer.own_changed(snapshot, now)));
    }

    fn recount(&mut self) {
        let counted = self.counted();
        self.redraw(|viewer, now| viewer.count(counted, now));
    }

    fn panel_opened(&mut self, open: bool) {
        if self.panel_open != open {
            self.panel_open = open;
            self.redraw(|viewer, now| viewer.panel_opened(open, now));
        }
    }

    fn redraw(&mut self, change: impl FnOnce(&mut Viewer, Moment) -> Option<IslandSnapshot>) {
        if self.viewer.is_none() {
            return;
        }
        let now = self.moment();
        let agents = self.switches.agents();
        let shown = self.viewer.as_mut().and_then(|viewer| {
            viewer.switch_agents(agents);
            change(viewer, now)
        });
        if let Some(snapshot) = shown {
            (self.show)(snapshot);
        }
    }
}

impl SyncBridge {
    pub(crate) fn new(
        latest: Latest,
        switches: SpeedWindowSwitches,
        clock: Clock,
        show: Show,
    ) -> Arc<SyncBridge> {
        let screen = Screen {
            viewer: None,
            latest,
            panel_open: false,
            switches,
            clock,
            stopwatch: Box::new(Instant::now),
            show,
        };
        SyncBridge::on_network(screen, Arc::new(Tailnet), HubTimings::default())
    }

    fn on_network(
        screen: Screen,
        network: Arc<dyn Network>,
        timings: HubTimings,
    ) -> Arc<SyncBridge> {
        Arc::new(SyncBridge {
            hub: Mutex::default(),
            screen: Mutex::new(screen),
            copies: Mutex::default(),
            wishes: Mutex::default(),
            own_update: Mutex::default(),
            own_program: OnceLock::new(),
            book_file: OnceLock::new(),
            data_events: OnceLock::new(),
            peer_usage: OnceLock::new(),
            network,
            timings,
        })
    }

    pub(crate) fn peer_output(self: &Arc<Self>) -> Box<dyn PeerOutput> {
        Box::new(HubOutput(Arc::clone(self)))
    }

    pub(crate) fn connect_engine(&self, data_events: Sender<DataEvent>) {
        let _ = self.data_events.set(data_events);
    }

    pub(crate) fn keep_shared_settings_in(&self, file: PathBuf) {
        let _ = self.book_file.set(file);
    }

    pub(crate) fn connect_usage(&self, arrived: impl Fn(&str, UsageParts) + Send + Sync + 'static) {
        let _ = self.peer_usage.set(Box::new(arrived));
    }

    pub(crate) fn apply(self: &Arc<Self>, sync: &SyncSettings) {
        let own_program = self.own_program.get();
        let takes_update = own_program.is_some_and(|program| program.can_install());
        let wanted = hub_settings(sync, takes_update);
        let mut hub = lock(&self.hub);
        if hub.as_ref().map(Hub::settings) == wanted.as_ref() {
            return;
        }
        if let Some(old) = hub.take() {
            old.stop();
        }
        lock(&self.screen).show_only_own();
        lock(&self.copies).forget_machines();
        let Some(settings) = wanted else {
            self.tell_engine(DataEvent::PeersWanted(false));
            return;
        };
        lock(&self.screen).expect_machines(&settings);
        let new = hub.insert(Hub::new(settings));
        let shared = lock(&self.copies).own_shared();
        if let Some(shared) = shared {
            new.own_shared(shared);
        }
        new.own_update(*lock(&self.own_update));
        self.tell_engine(DataEvent::PeersWanted(true));
        new.start_on(
            Arc::new(HubEvents(Arc::clone(self))),
            Arc::clone(&self.network),
            self.timings,
        );
    }

    pub(crate) fn recount(&self) {
        lock(&self.screen).recount();
    }

    pub(crate) fn status(&self) -> Option<HubStatus> {
        self.hub().map(|hub| hub.status())
    }

    pub(crate) fn ask_usage(&self, period: UsagePeriod) {
        if let Some(hub) = self.hub() {
            hub.ask_usage(period);
        }
    }

    fn hub(&self) -> Option<Hub> {
        lock(&self.hub).clone()
    }

    pub(crate) fn own_changed(&self, snapshot: IslandSnapshot) {
        lock(&self.screen).own_changed(snapshot);
    }

    pub(crate) fn tick(&self, panel_open: bool) {
        let mut screen = lock(&self.screen);
        screen.panel_opened(panel_open);
        screen.redraw(Viewer::tick);
    }

    fn tell_engine(&self, event: DataEvent) {
        if let Some(data_events) = self.data_events.get() {
            let _ = data_events.send(event);
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hub_settings(sync: &SyncSettings, takes_update: bool) -> Option<HubSettings> {
    if !sync.is_on() {
        return None;
    }
    let Some(name) = sync.usable_name() else {
        log_line!("sync: off, set a name in [sync]");
        return None;
    };
    Some(HubSettings {
        name: name.to_string(),
        icon: sync.shown_icon(),
        port: sync.port(),
        connect: sync.connect.clone(),
        accept: sync.accept.clone(),
        version: own_version(),
        takes_update,
    })
}

pub(crate) struct BridgeControl(pub(crate) Arc<SyncBridge>);

impl MachinesControl for BridgeControl {
    fn apply(&self, sync: &SyncSettings) {
        self.0.apply(sync);
    }

    fn status(&self) -> Option<HubStatus> {
        self.0.status()
    }

    fn recount(&self) {
        self.0.recount();
    }

    fn want(&self, host: &str, wish: MachineWish) -> Result<(), WishRefusal> {
        let hub = self.0.hub().ok_or(WishRefusal::NotReachable)?;
        hub.want(host, wish)
    }

    fn take_wishes(&self) -> Wishes {
        let mut wishes = lock(&self.0.wishes);
        Wishes {
            icon: wishes.icon.take(),
            name: wishes.name.take(),
            update: None,
        }
    }

    fn newest_version(&self) -> Version {
        let own_program = self.0.own_program.get();
        own_program.map_or_else(own_version, |program| program.newest_version())
    }
}

impl MachinesLink for BridgeControl {
    fn status(&self) -> Option<HubStatus> {
        self.0.status()
    }

    fn ask_usage(&self, period: UsagePeriod) {
        self.0.ask_usage(period);
    }
}

struct HubOutput(Arc<SyncBridge>);

impl PeerOutput for HubOutput {
    fn own_view(&mut self, view: ViewSettings) {
        lock(&self.0.copies).own_viewed(&view);
        if let Some(hub) = self.0.hub() {
            hub.own_view(view);
        }
    }

    fn limits(&mut self, peer: &str, limits: &[MachineLimits]) {
        if let Some(hub) = self.0.hub() {
            hub.limits(peer, limits);
        }
    }

    fn state(&mut self, peer: &str, snapshot: &IslandSnapshot) {
        if let Some(hub) = self.0.hub() {
            hub.state(peer, snapshot);
        }
    }

    fn usage(&mut self, peer: &str, usage: &UsageParts) {
        if let Some(hub) = self.0.hub() {
            hub.usage(peer, usage);
        }
    }
}

struct HubEvents(Arc<SyncBridge>);

impl HubEvents {
    fn send_view(&self, peer: &str, view: Option<ViewSettings>) {
        self.0.tell_engine(DataEvent::PeerView {
            peer: peer.to_string(),
            view: view.map(Box::new),
        });
    }

    fn redraw(&self, change: impl FnOnce(&mut Viewer, Moment) -> Option<IslandSnapshot>) {
        lock(&self.0.screen).redraw(change);
    }
}

impl PeerEvents for HubEvents {
    fn joined(&self, peer: &str, icon: MachineIcon, former_name: Option<&str>) {
        lock(&self.0.copies).forget(peer);
        if let Some(former_name) = former_name {
            self.redraw(|viewer, now| viewer.peer_renamed(former_name, now));
        }
        self.redraw(|viewer, now| viewer.peer_joined(peer, icon, now));
    }

    fn view(&self, peer: &str, view: ViewSettings) {
        lock(&self.0.copies).viewed(peer, &view);
        self.send_view(peer, Some(view));
    }

    fn shared(&self, peer: &str, news: SharedNews) {
        lock(&self.0.copies).shared(peer, news);
    }

    fn wanted(&self, _peer: &str, wish: MachineWish) {
        lock(&self.0.wishes).add(wish);
    }

    fn usage_wanted(&self, peer: &str, period: UsagePeriod) {
        self.0.tell_engine(DataEvent::PeerUsageRequested {
            peer: peer.to_string(),
            period,
        });
    }

    fn limits(&self, peer: &str, limits: Vec<MachineLimits>) {
        self.redraw(|viewer, _| {
            viewer.peer_limits(peer, limits);
            None
        });
    }

    fn state(&self, peer: &str, snapshot: IslandSnapshot) {
        self.redraw(|viewer, now| viewer.peer_changed(peer, snapshot, now));
    }

    fn usage(&self, peer: &str, usage: UsageParts) {
        if let Some(arrived) = self.0.peer_usage.get() {
            arrived(peer, usage);
        }
    }

    fn left(&self, peer: &str) {
        lock(&self.0.copies).forget(peer);
        self.send_view(peer, None);
        self.redraw(|viewer, now| viewer.peer_left(peer, now));
    }
}
