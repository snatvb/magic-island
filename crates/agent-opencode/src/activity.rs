use std::path::Path;

use chrono::{DateTime, TimeDelta, Utc};
use rusqlite::{Connection, params};

use std::time::Duration;

use crate::open_read_only;

pub const QUIET_LIMIT: TimeDelta = TimeDelta::minutes(5);
pub const TOOL_QUIET_LIMIT: TimeDelta = TimeDelta::minutes(60);

const TURN_PARTS: &str = "select max(time_updated), count(case when type = 'tool' and json_extract(data, '$.state.status') not in ('completed', 'error') then 1 end) from session_part where session_id = ?1 and time_created >= ?2";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusyRun {
    pub id: String,
    pub since: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCodeActivity {
    pub session_id: String,
    pub last_part: Option<DateTime<Utc>>,
    pub tool_running: bool,
}

pub fn quiet_limit(tool_running: bool) -> TimeDelta {
    if tool_running {
        TOOL_QUIET_LIMIT
    } else {
        QUIET_LIMIT
    }
}

pub fn read_activity(
    db: &Path,
    runs: &[BusyRun],
    busy_timeout: Duration,
) -> rusqlite::Result<Vec<OpenCodeActivity>> {
    let connection = open_read_only(db, busy_timeout)?;
    runs.iter()
        .map(|run| fetch_activity(&connection, run))
        .collect()
}

fn fetch_activity(connection: &Connection, run: &BusyRun) -> rusqlite::Result<OpenCodeActivity> {
    let mut statement = connection.prepare_cached(TURN_PARTS)?;
    let (last_part, running_tools) = statement
        .query_row(params![run.id, run.since.timestamp_millis()], |row| {
            Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, i64>(1)?))
        })?;
    Ok(OpenCodeActivity {
        session_id: run.id.clone(),
        last_part: last_part.and_then(DateTime::from_timestamp_millis),
        tool_running: running_tools > 0,
    })
}

#[cfg(test)]
mod tests;
