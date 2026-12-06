use std::sync::Arc;

use magic_island_agent_claude::ClaudeSpec;
use magic_island_core::agent::AgentSpec;
use magic_island_core::settings::Settings;

use super::{environment, logs_root, opencode_db};
use crate::cli::Options;
use magic_island_agent_opencode::OpenCodeSpec;

pub(super) fn agent_specs(
    options: &Options,
    settings: &Settings,
) -> Result<Vec<Arc<dyn AgentSpec>>, String> {
    let root = logs_root(options.logs_dir.as_deref(), environment)
        .ok_or("cannot find the Claude logs folder; pass --logs-dir")?;
    let mut specs: Vec<Arc<dyn AgentSpec>> = vec![Arc::new(ClaudeSpec::new(
        root,
        settings.session_filters.clone(),
    ))];
    if let Some(db) = opencode_db(
        options.opencode_db.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    ) {
        specs.push(Arc::new(OpenCodeSpec::new(db)));
    }
    Ok(specs)
}
