use std::collections::HashMap;

use magic_island_island::{IslandSnapshot, SessionRow};
use magic_island_settings::SpeedWindow;
use slint::SharedString;

use crate::RowView;

use super::expanded::speed_amount;
use super::fold::working_rows;

#[derive(PartialEq, Eq, Hash)]
struct AgentKey {
    provider: SharedString,
    id: SharedString,
}

impl AgentKey {
    fn of_row(row: &SessionRow) -> AgentKey {
        AgentKey {
            provider: row.provider.key().into(),
            id: row.id.as_str().into(),
        }
    }

    fn of_view(view: &RowView) -> AgentKey {
        AgentKey {
            provider: view.provider.clone(),
            id: view.id.clone(),
        }
    }
}

#[derive(Default)]
pub(super) struct RowSpeeds {
    window: Option<SpeedWindow>,
    last: HashMap<AgentKey, SharedString>,
}

impl RowSpeeds {
    pub(super) fn remember(&mut self, snapshot: &IslandSnapshot, window: Option<SpeedWindow>) {
        if self.window != window {
            self.window = window;
            self.last.clear();
        }
        if window.is_none() {
            return;
        }
        let mut before = std::mem::take(&mut self.last);
        self.last = working_rows(&snapshot.rows)
            .filter_map(|row| {
                let key = AgentKey::of_row(row);
                let speed = match row.tokens_per_second {
                    Some(fresh) => speed_amount(fresh).as_str().into(),
                    None => before.remove(&key)?,
                };
                Some((key, speed))
            })
            .collect();
    }

    pub(super) fn fill_silent(&self, views: &mut [RowView]) {
        for view in views.iter_mut().filter(|view| view.speed.is_empty()) {
            if let Some(speed) = self.last.get(&AgentKey::of_view(view)) {
                view.speed = speed.clone();
                view.speed_held = true;
            }
        }
    }
}
