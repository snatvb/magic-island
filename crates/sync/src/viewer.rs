use std::borrow::Cow;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::NaiveDate;

use magic_island_domain::period::Period;
use magic_island_island::{Collapsed, IslandSnapshot, SessionRow};

use crate::merged;
use crate::registry::key_of;

#[cfg(test)]
mod tests;

const REDRAW_INTERVAL: Duration = Duration::from_secs(5);
const OPEN_PANEL_REDRAW_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub instant: Instant,
    pub today: NaiveDate,
}

#[derive(Default)]
pub struct Viewer {
    own: Option<IslandSnapshot>,
    peers: BTreeMap<String, Peer>,
    waiting: Waiting,
    last_shown: Option<Instant>,
    panel_open: bool,
}

struct Peer {
    name: String,
    snapshot: IslandSnapshot,
    counted_on: NaiveDate,
    connected: bool,
}

impl Peer {
    fn outdated(&self, today: NaiveDate) -> bool {
        !self.connected && self.counted_on != today
    }

    fn seen_in(&self, own_period: Period) -> Cow<'_, IslandSnapshot> {
        if self.connected {
            Cow::Borrowed(&self.snapshot)
        } else {
            Cow::Owned(gone(self.snapshot.clone(), own_period))
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Waiting {
    #[default]
    Nothing,
    ForInterval,
    ForNextTick,
}

impl Viewer {
    pub fn into_own(self) -> Option<IslandSnapshot> {
        self.own
    }

    pub fn own_changed(&mut self, snapshot: IslandSnapshot, now: Moment) -> IslandSnapshot {
        self.forget_peers_of_other_days(now.today);
        let shown = self.with_peers(&snapshot);
        self.own = Some(snapshot);
        self.mark_shown(now.instant);
        shown
    }

    pub fn peer_changed(
        &mut self,
        peer: &str,
        snapshot: IslandSnapshot,
        now: Moment,
    ) -> Option<IslandSnapshot> {
        self.forget_peers_of_other_days(now.today);
        let key = key_of(peer);
        let last = self
            .peers
            .get(&key)
            .filter(|known| known.connected)
            .map(|known| &known.snapshot);
        let unchanged = last == Some(&snapshot);
        let urgent = last.is_none_or(|last| {
            running_count(last) != running_count(&snapshot) || last.period != snapshot.period
        });
        self.peers.insert(
            key,
            Peer {
                name: peer.to_string(),
                snapshot,
                counted_on: now.today,
                connected: true,
            },
        );
        if urgent {
            self.show(now.instant)
        } else {
            if !unchanged {
                self.waiting = self.waiting.max(Waiting::ForInterval);
            }
            None
        }
    }

    pub fn peer_left(&mut self, peer: &str, now: Moment) -> Option<IslandSnapshot> {
        self.forget_peers_of_other_days(now.today);
        let before = self.everything();
        self.peers.get_mut(&key_of(peer))?.connected = false;
        self.peers.retain(|_, known| !known.outdated(now.today));
        if self.everything() == before {
            None
        } else {
            self.show(now.instant)
        }
    }

    pub fn panel_opened(&mut self, open: bool, now: Moment) -> Option<IslandSnapshot> {
        self.forget_peers_of_other_days(now.today);
        self.panel_open = open;
        if open && self.waiting != Waiting::Nothing {
            self.show(now.instant)
        } else {
            None
        }
    }

    pub fn tick(&mut self, now: Moment) -> Option<IslandSnapshot> {
        self.forget_peers_of_other_days(now.today);
        let due = match self.waiting {
            Waiting::Nothing => false,
            Waiting::ForInterval => self.interval_passed(now.instant),
            Waiting::ForNextTick => true,
        };
        if due { self.show(now.instant) } else { None }
    }

    fn show(&mut self, now: Instant) -> Option<IslandSnapshot> {
        let shown = self.everything()?;
        self.mark_shown(now);
        Some(shown)
    }

    fn mark_shown(&mut self, now: Instant) {
        self.waiting = Waiting::Nothing;
        self.last_shown = Some(now);
    }

    fn interval_passed(&self, now: Instant) -> bool {
        let interval = if self.panel_open {
            OPEN_PANEL_REDRAW_INTERVAL
        } else {
            REDRAW_INTERVAL
        };
        self.last_shown
            .is_none_or(|shown| now.saturating_duration_since(shown) >= interval)
    }

    fn everything(&self) -> Option<IslandSnapshot> {
        self.own.as_ref().map(|own| self.with_peers(own))
    }

    fn with_peers(&self, own: &IslandSnapshot) -> IslandSnapshot {
        let seen: Vec<(&str, Cow<'_, IslandSnapshot>)> = self
            .peers
            .values()
            .map(|peer| (peer.name.as_str(), peer.seen_in(own.period)))
            .collect();
        merged(
            own,
            seen.iter().map(|(name, snapshot)| (*name, &**snapshot)),
        )
    }

    fn forget_peers_of_other_days(&mut self, today: NaiveDate) {
        if !self.peers.values().any(|peer| peer.outdated(today)) {
            return;
        }
        let before = self.everything();
        self.peers.retain(|_, peer| !peer.outdated(today));
        if self.everything() != before {
            self.waiting = Waiting::ForNextTick;
        }
    }
}

fn running_count(snapshot: &IslandSnapshot) -> usize {
    match snapshot.collapsed {
        Collapsed::Running { count, .. } => count,
        Collapsed::Idle { .. } => 0,
    }
}

fn gone(snapshot: IslandSnapshot, own_period: Period) -> IslandSnapshot {
    let mut gone = IslandSnapshot {
        collapsed: Collapsed::Idle {
            usd: Some(known_usd(&snapshot, own_period)),
        },
        live_tokens_per_second: None,
        combined: None,
        rows: if snapshot.period == own_period {
            finished_rows(snapshot.rows)
        } else {
            Vec::new()
        },
        ..snapshot
    };
    if gone.month_usd.is_none() {
        gone.month_usd = Some(0.0);
        gone.month_models.clear();
        gone.month_agents.clear();
    }
    gone
}

fn known_usd(snapshot: &IslandSnapshot, period: Period) -> f64 {
    match (period, &snapshot.collapsed) {
        (Period::Hours24, Collapsed::Idle { usd: Some(usd) }) if snapshot.period == period => *usd,
        (Period::Today | Period::Hours24, _) => snapshot.today_usd,
        (Period::Days7, _) => snapshot.week_usd,
        (Period::Days30, _) => snapshot.month_usd.unwrap_or(0.0),
    }
}

fn finished_rows(rows: Vec<SessionRow>) -> Vec<SessionRow> {
    rows.into_iter()
        .map(|row| SessionRow {
            tokens_per_second: None,
            running_since: None,
            children: finished_rows(row.children),
            ..row
        })
        .collect()
}
