use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Barrier, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone, Utc};

use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, IslandSnapshot, LimitRings, SessionRow};
use magic_island_protocol::{DataEvent, ViewSettings};
use magic_island_settings::SyncSettings;
use magic_island_sync::{PeerEvents, merged};

use super::{HubEvents, Show, SyncBridge};

const ROUNDS: u32 = 500;
const SLOW_SHOW_YIELDS: usize = 5_000;

struct Desk {
    bridge: Arc<SyncBridge>,
    hub_events: HubEvents,
    shown: Receiver<IslandSnapshot>,
    next_show_is_slow: Arc<AtomicBool>,
    data_events: Receiver<DataEvent>,
    millis: Arc<AtomicU64>,
    local_time: Arc<Mutex<DateTime<Utc>>>,
}

impl Desk {
    fn new() -> Desk {
        let (screen, shown) = mpsc::channel();
        let next_show_is_slow = Arc::<AtomicBool>::default();
        let slow = Arc::clone(&next_show_is_slow);
        let show: Show = Arc::new(move |snapshot| {
            if slow.swap(false, Ordering::Relaxed) {
                for _ in 0..SLOW_SHOW_YIELDS {
                    thread::yield_now();
                }
            }
            screen.send(snapshot).unwrap();
        });
        let millis = Arc::<AtomicU64>::default();
        let local_time = Arc::new(Mutex::new(local(22, 12, 0)));
        let (start, passed, now) = (Instant::now(), millis.clone(), local_time.clone());
        let bridge = SyncBridge::with_stopwatch(
            &named(Some("pc")),
            Box::new(move || *now.lock().unwrap()),
            Box::new(move || start + Duration::from_millis(passed.load(Ordering::Relaxed))),
            show,
        )
        .unwrap();
        let (sender, data_events) = mpsc::channel();
        Desk {
            hub_events: HubEvents {
                bridge: Arc::clone(&bridge),
                data_events: sender,
            },
            bridge,
            shown,
            next_show_is_slow,
            data_events,
            millis,
            local_time,
        }
    }

    fn with_own_and_peer(own: &IslandSnapshot, peer: &IslandSnapshot) -> Desk {
        let desk = Desk::new();
        desk.bridge.own_changed(own.clone());
        desk.hub_events.state("mac", peer.clone());
        assert_eq!(desk.newly_shown(), [own.clone(), both(own, peer)]);
        desk
    }

    fn tick_at(&self, millis: u64, panel_open: bool) -> Vec<IslandSnapshot> {
        self.millis.store(millis, Ordering::Relaxed);
        self.bridge.tick(panel_open);
        self.newly_shown()
    }

    fn newly_shown(&self) -> Vec<IslandSnapshot> {
        self.shown.try_iter().collect()
    }

    fn newly_sent(&self) -> Vec<DataEvent> {
        self.data_events.try_iter().collect()
    }
}

fn local(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Local
        .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
        .unwrap()
        .to_utc()
}

fn named(name: Option<&str>) -> SyncSettings {
    SyncSettings {
        name: name.map(str::to_string),
        connect: vec!["mac".to_string()],
        ..SyncSettings::default()
    }
}

fn running(count: usize, today_usd: f64) -> IslandSnapshot {
    let mut row = SessionRow::new(Provider::Claude, "session");
    row.running_since = Some(local(22, 11, 0));
    IslandSnapshot {
        collapsed: Collapsed::Running {
            providers: vec![Provider::Claude],
            total_usd: today_usd,
            count,
        },
        live_tokens_per_second: None,
        combined: None,
        period: Period::Today,
        rows: vec![row],
        limit_groups: Vec::new(),
        rings: LimitRings::default(),
        today_usd,
        week_usd: 0.0,
        month_usd: None,
        today_models: Vec::new(),
        today_agents: Vec::new(),
        week_models: Vec::new(),
        week_agents: Vec::new(),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models: BTreeSet::new(),
        models_seen: BTreeSet::new(),
        reported_models: BTreeSet::new(),
    }
}

fn both(own: &IslandSnapshot, peer: &IslandSnapshot) -> IslandSnapshot {
    merged(own, [("mac", peer)])
}

#[test]
fn a_bridge_needs_a_machine_in_a_list_and_a_machine_name() {
    let only_accepts = SyncSettings {
        connect: Vec::new(),
        accept: vec!["mac".to_string()],
        ..named(Some("pc"))
    };
    let no_machines = SyncSettings {
        connect: Vec::new(),
        ..named(Some("pc"))
    };
    for (sync, created) in [
        (SyncSettings::default(), false),
        (no_machines, false),
        (named(None), false),
        (named(Some("a/b")), false),
        (named(Some("pc")), true),
        (only_accepts, true),
    ] {
        let bridge =
            SyncBridge::from_settings(&sync, Box::new(|| DateTime::UNIX_EPOCH), Arc::new(|_| {}));
        assert_eq!(bridge.is_some(), created, "{sync:?}");
    }
}

#[test]
fn without_a_peer_the_own_snapshot_is_shown_unchanged() {
    let desk = Desk::new();
    let own = running(1, 1.0);
    desk.bridge.own_changed(own.clone());
    assert_eq!(desk.newly_shown(), [own]);
}

#[test]
fn the_first_state_of_a_peer_is_shown_at_once() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(2, 2.0));
    assert_eq!(desk.newly_sent(), []);
}

#[test]
fn a_dollar_change_of_a_peer_is_shown_once_after_five_seconds() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(1, 2.0));
    let changed = running(1, 3.0);
    desk.hub_events.state("mac", changed.clone());
    assert_eq!(desk.newly_shown(), []);
    assert_eq!(desk.tick_at(1_000, false), []);
    assert_eq!(desk.tick_at(4_000, false), []);
    assert_eq!(desk.tick_at(5_000, false), [both(&own, &changed)]);
    assert_eq!(desk.tick_at(10_000, false), []);
}

#[test]
fn an_open_panel_shows_a_dollar_change_a_second_after_the_last_draw() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(1, 2.0));
    for (usd, too_early, due) in [(3.0, None, 1_000), (4.0, Some(1_999), 2_000)] {
        let changed = running(1, usd);
        desk.hub_events.state("mac", changed.clone());
        if let Some(millis) = too_early {
            assert_eq!(desk.tick_at(millis, true), []);
        }
        assert_eq!(desk.tick_at(due, true), [both(&own, &changed)]);
    }

    let changed = running(1, 5.0);
    desk.hub_events.state("mac", changed.clone());
    assert_eq!(desk.tick_at(3_000, false), []);
    assert_eq!(desk.tick_at(7_000, false), [both(&own, &changed)]);
}

#[test]
fn the_view_of_a_peer_goes_to_the_data_thread() {
    let desk = Desk::new();
    let view = ViewSettings {
        period: Period::Days30,
        ..ViewSettings::default()
    };
    desk.hub_events.view("mac", view.clone());
    let expected = DataEvent::PeerView {
        peer: "mac".to_string(),
        view: Some(Box::new(view)),
    };
    assert_eq!(desk.newly_sent(), [expected]);
}

#[test]
fn a_peer_that_left_is_not_watched_and_its_rows_no_longer_run() {
    let desk = Desk::with_own_and_peer(&running(1, 1.0), &running(1, 2.0));
    desk.hub_events.left("mac");
    let expected = DataEvent::PeerView {
        peer: "mac".to_string(),
        view: None,
    };
    assert_eq!(desk.newly_sent(), [expected]);

    let shown = desk.newly_shown();
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].today_usd, 3.0);
    let running_rows: Vec<&str> = shown[0]
        .rows
        .iter()
        .filter(|row| row.running_since.is_some())
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(running_rows, ["session"]);
    assert_eq!(shown[0].rows.len(), 2);
}

#[test]
fn a_peer_that_left_is_forgotten_at_local_midnight() {
    let own = running(1, 1.0);
    let desk = Desk::with_own_and_peer(&own, &running(1, 2.0));
    *desk.local_time.lock().unwrap() = local(22, 0, 0);
    desk.hub_events.left("mac");
    assert_eq!(desk.newly_shown().len(), 1);
    *desk.local_time.lock().unwrap() = local(22, 23, 59);
    assert_eq!(desk.tick_at(1_000, false), []);
    *desk.local_time.lock().unwrap() = local(23, 0, 0);
    assert_eq!(desk.tick_at(2_000, false), [own]);
}

#[test]
fn a_state_for_a_machine_that_is_not_connected_goes_nowhere() {
    let desk = Desk::new();
    let mut output = desk.bridge.peer_output();
    output.own_view(ViewSettings::default());
    output.state("mac", &running(1, 1.0));
    assert_eq!(desk.newly_shown(), []);
    assert_eq!(desk.newly_sent(), []);
}

#[test]
fn the_last_shown_snapshot_holds_the_newest_numbers_of_both_threads() {
    let desk = Desk::new();
    let (bridge, hub_events) = (&desk.bridge, &desk.hub_events);
    for round in 1..=ROUNDS {
        let own = running(1, f64::from(round));
        let peer = running(1 + round as usize % 2, f64::from(round) / 4.0);
        desk.next_show_is_slow.store(true, Ordering::Relaxed);
        let together = Barrier::new(2);
        thread::scope(|scope| {
            scope.spawn(|| {
                together.wait();
                bridge.own_changed(own.clone());
            });
            scope.spawn(|| {
                together.wait();
                hub_events.state("mac", peer.clone());
            });
        });
        let last = desk.newly_shown().pop();
        assert_eq!(last, Some(both(&own, &peer)), "round {round}");
    }
}
