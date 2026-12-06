use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::TimeZone;

use magic_island_core::island::SessionLink;
use magic_island_core::period::memory_floor;

use super::*;
use crate::t3_source::read_links;

pub(super) struct T3Part {
    db: PathBuf,
    pub(super) links: Vec<SessionLink>,
    unlinked: HashMap<SessionKey, Instant>,
    warned: bool,
}

impl T3Part {
    fn forget_linked(&mut self) {
        let links = &self.links;
        self.unlinked
            .retain(|key, _| !links.iter().any(|link| &link.child == key));
    }
}

impl<Tz: TimeZone> DataSource<Tz> {
    pub fn with_t3(self, db: PathBuf) -> DataSource<Tz> {
        DataSource {
            t3: Some(T3Part {
                db,
                links: Vec::new(),
                unlinked: HashMap::new(),
                warned: false,
            }),
            ..self
        }
    }

    pub(super) fn read_t3(&mut self) {
        let floor = memory_floor((self.clock)(), &self.tz);
        let Some(part) = self.t3.as_mut() else {
            return;
        };
        if !part.db.is_file() {
            part.links.clear();
            return;
        }
        match read_links(&part.db, floor) {
            Ok(links) => {
                part.links = links;
                part.forget_linked();
                part.warned = false;
            }
            Err(error) => {
                part.unlinked.clear();
                if !part.warned {
                    log_line!("t3: {error}");
                    part.warned = true;
                }
            }
        }
    }

    pub(super) fn awaits_links(
        &mut self,
        fresh: Vec<SessionKey>,
        now: Instant,
        wait: Duration,
    ) -> bool {
        let Some(part) = self.t3.as_mut() else {
            return false;
        };
        part.unlinked
            .extend(fresh.into_iter().map(|key| (key, now)));
        part.unlinked
            .retain(|_, appeared| now.duration_since(*appeared) < wait);
        !part.unlinked.is_empty()
    }
}
