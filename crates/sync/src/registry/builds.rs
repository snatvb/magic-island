use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use magic_island_protocol::{AskedUpdate, PeerBuild};
use magic_island_update::{UpdateProgress, UpdateStep, Version};

use super::key_of;
use crate::{Hello, PROTOCOL_VERSION};

const ANSWER_EXPECTED_WITHIN: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub(super) struct Builds(HashMap<IpAddr, Build>);

struct Build {
    name_key: String,
    version: Version,
    takes_update: bool,
    speaks_other_protocol: bool,
    progress: Option<UpdateProgress>,
    asked: Option<Asked>,
}

struct Asked {
    version: Version,
    since: Instant,
    is_sent: bool,
}

impl Asked {
    fn is_overdue(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= ANSWER_EXPECTED_WITHIN
    }
}

impl Build {
    fn is_of_the_machine(&self, name_key: &str, version: Version) -> bool {
        self.name_key == name_key || self.version == version
    }

    fn forget_failure(&mut self) {
        let is_failure = |progress: &UpdateProgress| matches!(progress.step, UpdateStep::Failed(_));
        self.progress = self.progress.filter(|progress| !is_failure(progress));
    }

    fn ask(&mut self, version: Version, now: Instant, is_sent: bool) {
        self.forget_failure();
        self.asked = Some(Asked {
            version,
            since: now,
            is_sent,
        });
    }
}

impl Builds {
    pub fn greeted(&mut self, address: IpAddr, peer: &Hello) {
        let before = self.0.remove(&address);
        let Some(version) = peer.app else {
            return;
        };
        let name_key = key_of(&peer.name);
        let same_machine = before.filter(|build| build.is_of_the_machine(&name_key, version));
        let asked = same_machine.and_then(|build| build.asked);
        let mut build = Build {
            name_key,
            version,
            takes_update: peer.takes_update,
            speaks_other_protocol: peer.version != PROTOCOL_VERSION,
            progress: peer.update,
            asked: asked.filter(|asked| version < asked.version),
        };
        if build.asked.as_ref().is_some_and(|asked| !asked.is_sent) {
            build.forget_failure();
        }
        self.0.insert(address, build);
    }

    pub fn keep_only(&mut self, is_known: impl Fn(IpAddr) -> bool) {
        self.0.retain(|address, _| is_known(*address));
    }

    pub fn told(&mut self, address: IpAddr, progress: Option<UpdateProgress>) {
        if let Some(build) = self.0.get_mut(&address) {
            build.progress = progress;
        }
    }

    pub fn asked_now(&mut self, address: IpAddr, version: Version, now: Instant) {
        if let Some(build) = self.0.get_mut(&address) {
            build.ask(version, now, true);
        }
    }

    pub fn ask_later(&mut self, address: IpAddr, version: Version, now: Instant) -> bool {
        let takes_it = |build: &&mut Build| {
            build.speaks_other_protocol && build.takes_update && build.version < version
        };
        let Some(build) = self.0.get_mut(&address).filter(takes_it) else {
            return false;
        };
        build.ask(version, now, false);
        true
    }

    pub fn take_unsent(&mut self, address: IpAddr, now: Instant) -> Option<Version> {
        let build = self.0.get_mut(&address)?;
        let is_waiting = |asked: &&mut Asked| !asked.is_sent && !asked.is_overdue(now);
        let asked = build.asked.as_mut().filter(is_waiting)?;
        if !build.takes_update {
            return None;
        }
        asked.is_sent = true;
        Some(asked.version)
    }

    pub fn handed_over(&mut self, address: IpAddr, version: Version, now: Instant) {
        if let Some(asked) = self.wish(address, version) {
            asked.since = now;
        }
    }

    pub fn keep_for_later(&mut self, address: IpAddr, version: Version) {
        if let Some(asked) = self.wish(address, version) {
            asked.is_sent = false;
        }
    }

    fn wish(&mut self, address: IpAddr, version: Version) -> Option<&mut Asked> {
        let asked = self.0.get_mut(&address)?.asked.as_mut();
        asked.filter(|asked| asked.version == version)
    }

    pub fn status(&self, address: IpAddr, now: Instant) -> Option<PeerBuild> {
        let build = self.0.get(&address)?;
        Some(PeerBuild {
            version: build.version,
            takes_update: build.takes_update,
            speaks_other_protocol: build.speaks_other_protocol,
            progress: build.progress,
            asked: build.asked.as_ref().map(|asked| AskedUpdate {
                version: asked.version,
                is_overdue: asked.is_overdue(now),
            }),
        })
    }
}
