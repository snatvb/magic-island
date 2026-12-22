use std::sync::Arc;

use magic_island_agent_antigravity::{AntigravityLimits, antigravity_program};
use magic_island_agent_claude::ClaudeSpec;
use magic_island_agent_grok::{GrokLimits, grok_program};
use magic_island_domain::agent::AgentSpec;
use magic_island_domain::session::Provider;
use magic_island_settings::Settings;

use magic_island_agent_codex::CodexSpec;
use magic_island_agent_opencode::{OpenCodeSpec, is_opencode_executable};
use magic_island_limit_fetch::LimitsSource;
use magic_island_platform::{HOME_VAR, running_process};
use magic_island_store::cli::Options;
use magic_island_store::{codex_home, environment, logs_root, opencode_db};

pub(super) fn agent_specs(
    options: &Options,
    settings: &Settings,
) -> Result<Vec<Arc<dyn AgentSpec>>, String> {
    let root = logs_root(options.logs_dir.as_deref(), environment)
        .ok_or("cannot find the Claude logs folder; pass --logs-dir")?;
    let mut specs: Vec<Arc<dyn AgentSpec>> = vec![Arc::new(
        ClaudeSpec::new(root, settings.session_filters.clone()).with_home_var(HOME_VAR),
    )];
    if let Some(db) = opencode_db(
        options.opencode_db.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    ) {
        specs.push(Arc::new(OpenCodeSpec::new(db).with_process_probe(
            Arc::new(|| running_process(is_opencode_executable)),
        )));
    }
    if let Some(home) = codex_home(
        options.codex_home.as_deref(),
        options.logs_dir.as_deref(),
        environment,
    ) {
        specs.push(Arc::new(CodexSpec::new(home).with_home_var(HOME_VAR)));
    }
    Ok(specs)
}

pub fn limit_sources(options: &Options, settings: &Settings) -> Vec<LimitsSource> {
    let mut sources: Vec<LimitsSource> = agent_specs(options, settings)
        .unwrap_or_default()
        .iter()
        .filter_map(|spec| limits_source(spec.as_ref()))
        .collect();
    sources.extend(antigravity_source(options));
    sources.extend(grok_source(options));
    sources
}

fn antigravity_source(options: &Options) -> Option<LimitsSource> {
    let program = antigravity_program(
        options.agy.as_deref(),
        options.logs_dir.as_deref(),
        HOME_VAR,
        environment,
    )?;
    Some(LimitsSource {
        provider: Provider::Antigravity,
        probe: Arc::new(AntigravityLimits::new(program)),
    })
}

fn grok_source(options: &Options) -> Option<LimitsSource> {
    let program = grok_program(
        options.grok.as_deref(),
        options.logs_dir.as_deref(),
        HOME_VAR,
        environment,
    )?;
    Some(LimitsSource {
        provider: Provider::Grok,
        probe: Arc::new(GrokLimits::new(program)),
    })
}

fn limits_source(spec: &dyn AgentSpec) -> Option<LimitsSource> {
    Some(LimitsSource {
        provider: spec.provider(),
        probe: spec.limits()?,
    })
}
