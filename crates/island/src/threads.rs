use std::collections::HashMap;

use chrono::{DateTime, Utc};

use magic_island_domain::session::{Provider, Session};

use super::SessionLink;

#[cfg(test)]
mod tests;

type SessionKey<'s> = (Provider, &'s str);

pub(super) fn session_key(session: &Session) -> SessionKey<'_> {
    (session.provider(), session.id())
}

struct ThreadGraph<'s> {
    sessions: &'s [&'s Session],
    index: HashMap<SessionKey<'s>, usize>,
    parent_of: HashMap<SessionKey<'s>, SessionKey<'s>>,
    eligible: Vec<bool>,
    top: HashMap<SessionKey<'s>, Option<usize>>,
}

impl<'s> ThreadGraph<'s> {
    fn eligible_at(&self, key: &SessionKey<'s>) -> Option<usize> {
        self.index
            .get(key)
            .copied()
            .filter(|&position| self.eligible[position])
    }

    fn cycle_root(&self, cycle: &[SessionKey<'s>]) -> Option<usize> {
        cycle
            .iter()
            .filter_map(|key| self.eligible_at(key))
            .min_by_key(|&position| session_key(self.sessions[position]))
    }

    fn topmost_eligible(&mut self, start: SessionKey<'s>) -> Option<usize> {
        let mut walked: Vec<SessionKey<'s>> = Vec::new();
        let mut on_walk: HashMap<SessionKey<'s>, usize> = HashMap::new();
        let mut current = start;
        let mut above = loop {
            if let Some(&known) = self.top.get(&current) {
                break known;
            }
            if let Some(&entry) = on_walk.get(&current) {
                let root = self.cycle_root(&walked[entry..]);
                for key in walked.drain(entry..) {
                    self.top.insert(key, root);
                }
                break root;
            }
            on_walk.insert(current, walked.len());
            walked.push(current);
            match self.parent_of.get(&current) {
                Some(&parent) => current = parent,
                None => break None,
            }
        };
        for key in walked.into_iter().rev() {
            above = above.or(self.eligible_at(&key));
            self.top.insert(key, above);
        }
        self.top.get(&start).copied().flatten()
    }
}

pub(super) fn thread_roots<'s>(
    sessions: &'s [&'s Session],
    links: &'s [SessionLink],
    memory_floor: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Vec<Option<usize>> {
    let mut graph = ThreadGraph {
        sessions,
        index: sessions
            .iter()
            .enumerate()
            .map(|(position, session)| (session_key(session), position))
            .collect(),
        parent_of: links
            .iter()
            .map(|link| {
                (
                    (link.child.0, link.child.1.as_str()),
                    (link.parent.0, link.parent.1.as_str()),
                )
            })
            .collect(),
        eligible: sessions
            .iter()
            .map(|session| {
                session.running_since(now).is_some()
                    || session.last_activity().is_some_and(|at| at >= memory_floor)
            })
            .collect(),
        top: HashMap::new(),
    };
    (0..sessions.len())
        .map(|position| {
            if !graph.eligible[position] {
                return None;
            }
            graph
                .topmost_eligible(session_key(sessions[position]))
                .or(Some(position))
        })
        .collect()
}
