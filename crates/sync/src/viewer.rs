use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use chrono::NaiveDate;

use magic_island_domain::period::Period;
use magic_island_island::{Collapsed, IslandSnapshot, SessionRow};

use crate::merged;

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
    snapshot: IslandSnapshot,
    left_on: Option<NaiveDate>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Waiting {
    #[default]
    Nothing,
    ForInterval,
    ForNextTick,
}

impl Viewer {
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
        let connected = self
            .peers
            .get(peer)
            .filter(|known| known.left_on.is_none())
            .map(|known| &known.snapshot);
        if connected == Some(&snapshot) {
            return None;
        }
        let urgent = connected.is_none_or(|last| {
            running_count(last) != running_count(&snapshot) || last.period != snapshot.period
        });
        self.peers.insert(
            peer.to_string(),
            Peer {
                snapshot,
                left_on: None,
            },
        );
        if urgent {
            self.show(now.instant)
        } else {
            self.waiting = self.waiting.max(Waiting::ForInterval);
            None
        }
    }

    pub fn peer_left(&mut self, peer: &str, now: Moment) -> Option<IslandSnapshot> {
        self.forget_peers_of_other_days(now.today);
        let left = self
            .peers
            .get_mut(peer)
            .filter(|known| known.left_on.is_none())?;
        left.left_on = Some(now.today);
        let finished = finished(left.snapshot.clone());
        if finished == left.snapshot {
            return None;
        }
        left.snapshot = finished;
        self.show(now.instant)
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
        merged(
            own,
            self.peers
                .iter()
                .map(|(name, peer)| (name.as_str(), &peer.snapshot)),
        )
    }

    fn forget_peers_of_other_days(&mut self, today: NaiveDate) {
        let outdated = |peer: &Peer| peer.left_on.is_some_and(|day| day != today);
        if !self.peers.values().any(outdated) {
            return;
        }
        let before = self.everything();
        self.peers.retain(|_, peer| !outdated(peer));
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

fn finished(snapshot: IslandSnapshot) -> IslandSnapshot {
    let collapsed = match snapshot.collapsed {
        Collapsed::Running { .. } => Collapsed::Idle {
            usd: period_usd(&snapshot),
        },
        idle @ Collapsed::Idle { .. } => idle,
    };
    IslandSnapshot {
        collapsed,
        live_tokens_per_second: None,
        combined: None,
        rows: finished_rows(snapshot.rows),
        ..snapshot
    }
}

fn period_usd(snapshot: &IslandSnapshot) -> Option<f64> {
    match snapshot.period {
        Period::Today => Some(snapshot.today_usd),
        Period::Hours24 => Some(snapshot.rows.iter().map(|row| row.cost_usd).sum()),
        Period::Days7 => Some(snapshot.week_usd),
        Period::Days30 => snapshot.month_usd,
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
