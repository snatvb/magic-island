use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension};

pub const STEPS: &str = "steps";
pub const GEN_METADATA: &str = "gen_metadata";
const TRAJECTORY: &str = "trajectory_metadata_blob";

pub struct StepRow {
    pub idx: i64,
    pub kind: i64,
    pub status: i64,
    pub metadata: Option<Vec<u8>>,
}

pub struct CallRow {
    pub idx: i64,
    pub data: Option<Vec<u8>>,
}

pub fn has_tables(connection: &Connection, names: &[&str]) -> rusqlite::Result<bool> {
    let mut statement =
        connection.prepare("select name from sqlite_master where type = 'table'")?;
    let present: HashSet<String> = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(names.iter().all(|name| present.contains(*name)))
}

pub fn step_rows(connection: &Connection) -> rusqlite::Result<Vec<StepRow>> {
    let mut statement =
        connection.prepare("select idx, step_type, status, metadata from steps order by idx")?;
    statement
        .query_map([], |row| {
            Ok(StepRow {
                idx: row.get(0)?,
                kind: row.get(1)?,
                status: row.get(2)?,
                metadata: row.get(3)?,
            })
        })?
        .collect()
}

pub fn call_rows(connection: &Connection) -> rusqlite::Result<Vec<CallRow>> {
    let mut statement = connection.prepare("select idx, data from gen_metadata order by idx")?;
    statement
        .query_map([], |row| {
            Ok(CallRow {
                idx: row.get(0)?,
                data: row.get(1)?,
            })
        })?
        .collect()
}

pub fn workspace_blob(connection: &Connection) -> rusqlite::Result<Option<Vec<u8>>> {
    if !has_tables(connection, &[TRAJECTORY])? {
        return Ok(None);
    }
    let blob = connection
        .query_row(
            &format!("select data from {TRAJECTORY} limit 1"),
            [],
            |row| row.get::<_, Option<Vec<u8>>>(0),
        )
        .optional()?;
    Ok(blob.flatten())
}
