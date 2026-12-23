use chrono::TimeZone;

use magic_island_domain::session::{SUBAGENT_NAME, Session, short_id};
use magic_island_island::{IslandSnapshot, LimitRings, MachineLimits, SessionRow};

use crate::DataSource;
use crate::shown::shown_limits;

impl<Tz: TimeZone> DataSource<Tz> {
    pub(crate) fn shared_limits(&self) -> Vec<MachineLimits> {
        shown_limits(&self.limits, &self.speed)
            .into_iter()
            .filter(|(_, windows)| !windows.is_empty())
            .map(|(provider, windows)| MachineLimits { provider, windows })
            .collect()
    }

    pub(crate) fn shared_part(&self, snapshot: IslandSnapshot) -> IslandSnapshot {
        IslandSnapshot {
            limit_groups: Vec::new(),
            rings: LimitRings::default(),
            rows: self.shared_rows(snapshot.rows, |row| short_id(&row.id)),
            ..snapshot
        }
    }

    fn shared_rows(
        &self,
        rows: Vec<SessionRow>,
        name_without_session: fn(&SessionRow) -> String,
    ) -> Vec<SessionRow> {
        rows.into_iter()
            .map(|row| SessionRow {
                name: self
                    .session_of(&row)
                    .map_or_else(|| name_without_session(&row), title_or_short_id),
                children: self.shared_rows(row.children, |_| SUBAGENT_NAME.to_string()),
                ..row
            })
            .collect()
    }

    fn session_of(&self, row: &SessionRow) -> Option<&Session> {
        self.sessions()
            .find(|session| session.id() == row.id && session.provider() == row.provider)
    }
}

fn title_or_short_id(session: &Session) -> String {
    session
        .title()
        .map_or_else(|| short_id(session.id()), str::to_string)
}
