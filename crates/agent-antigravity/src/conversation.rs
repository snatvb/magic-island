use std::path::Path;

use magic_island_domain::session::{Lane, Provider, Session, SessionEvent};

use crate::db;
use crate::protobuf::ProtoError;

mod decode;
mod events;
mod models;
mod sql;
mod workspace;

#[derive(Debug)]
pub struct Loaded {
    pub session: Session,
    pub warnings: Vec<String>,
}

pub fn load(db_path: &Path, id: &str) -> rusqlite::Result<Option<Loaded>> {
    let connection = db::open(db_path)?;
    if !sql::has_tables(&connection, &[sql::STEPS, sql::GEN_METADATA])? {
        return Ok(None);
    }
    let mut warnings = Vec::new();
    let mut steps = Vec::new();
    for row in sql::step_rows(&connection)? {
        match decode::step(&row) {
            Ok(step) => steps.push(step),
            Err(error) => warnings.push(row_warning(id, "step", row.idx, error)),
        }
    }
    let mut calls = Vec::new();
    for row in sql::call_rows(&connection)? {
        match decode::call(&row) {
            Ok(call) => calls.push(call),
            Err(error) => warnings.push(row_warning(id, "call", row.idx, error)),
        }
    }
    let cwd = workspace_cwd(&connection, id, &mut warnings)?;
    let models = models::resolve(&calls);
    let answers = events::answers(id, &steps, &calls, &models);
    warnings.extend(answers.warnings);
    let mut events = Vec::new();
    events.extend(cwd.map(SessionEvent::Cwd));
    events.extend(
        events::turn_events(&steps, &calls)
            .into_iter()
            .map(|event| SessionEvent::Turn {
                lane: Lane::Main,
                event,
            }),
    );
    events.extend(answers.events);
    events.extend(last_model(&models));
    let mut session = Session::new(Provider::Antigravity, id.to_string());
    session.apply_events(events);
    Ok(Some(Loaded { session, warnings }))
}

fn workspace_cwd(
    connection: &rusqlite::Connection,
    id: &str,
    warnings: &mut Vec<String>,
) -> rusqlite::Result<Option<String>> {
    let Some(blob) = sql::workspace_blob(connection)? else {
        return Ok(None);
    };
    match workspace::cwd(&blob) {
        Ok(cwd) => Ok(cwd),
        Err(error) => {
            warnings.push(format!(
                "antigravity: workspace unreadable in conversation {id}: {error}"
            ));
            Ok(None)
        }
    }
}

fn last_model(models: &[Option<String>]) -> Option<SessionEvent> {
    let model = models.last()?.clone()?;
    Some(SessionEvent::Model {
        lane: Lane::Main,
        model,
    })
}

fn row_warning(id: &str, kind: &str, idx: i64, error: ProtoError) -> String {
    format!("antigravity: {kind} {idx} unreadable in conversation {id}, row skipped: {error}")
}

#[cfg(test)]
mod tests;
