use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{LimitsProbe, ProbeCommand, find_program};
use magic_island_domain::limits::{LimitKind, LimitWindow, LimitsError};
use serde::Deserialize;
use serde_json::{Value, json};

const PROGRAM: &str = "codex";
const CODEX_HOME_VAR: &str = "CODEX_HOME";
const CODEX_LIMIT_ID: &str = "codex";
const INITIALIZE_ID: u64 = 1;
const RATE_LIMITS_ID: u64 = 2;

#[derive(Deserialize)]
struct Response {
    result: Option<RateLimitsResult>,
    error: Option<RpcError>,
}

#[derive(Deserialize)]
struct RpcError {
    message: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RateLimitsResult {
    rate_limits_by_limit_id: Option<HashMap<String, RawSnapshot>>,
    rate_limits: Option<RawSnapshot>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawSnapshot {
    limit_id: Option<String>,
    primary: Option<RawWindow>,
    secondary: Option<RawWindow>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawWindow {
    window_duration_mins: Option<u32>,
    used_percent: Option<f64>,
    resets_at: Option<i64>,
}

pub fn is_rate_limits_answer(line: &str) -> bool {
    serde_json::from_str::<Value>(line)
        .is_ok_and(|value| value.get("id").and_then(Value::as_u64) == Some(RATE_LIMITS_ID))
}

pub fn parse_codex_limits(line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
    let response: Response = serde_json::from_str(line)
        .map_err(|err| LimitsError::new(format!("not valid json: {err}")))?;
    if let Some(error) = response.error {
        return Err(error
            .message
            .map_or_else(|| LimitsError::new("unknown error"), LimitsError::reported));
    }
    let snapshot = response
        .result
        .and_then(codex_snapshot)
        .ok_or_else(|| LimitsError::new("no codex limits"))?;
    Ok(snapshot_windows(&snapshot))
}

fn codex_snapshot(result: RateLimitsResult) -> Option<RawSnapshot> {
    let by_id = result
        .rate_limits_by_limit_id
        .and_then(|mut by_id| by_id.remove(CODEX_LIMIT_ID));
    by_id.or_else(|| result.rate_limits.filter(is_codex_snapshot))
}

fn is_codex_snapshot(snapshot: &RawSnapshot) -> bool {
    snapshot
        .limit_id
        .as_deref()
        .is_none_or(|limit_id| limit_id == CODEX_LIMIT_ID)
}

fn snapshot_windows(snapshot: &RawSnapshot) -> Vec<LimitWindow> {
    let mut windows: Vec<LimitWindow> = [snapshot.primary.as_ref(), snapshot.secondary.as_ref()]
        .into_iter()
        .flatten()
        .filter_map(window_of)
        .collect();
    windows.sort_by_key(|window| window.kind.clone());
    windows
}

fn window_of(raw: &RawWindow) -> Option<LimitWindow> {
    let window_minutes = raw.window_duration_mins?;
    let kind = LimitKind::of_plan_window(window_minutes)?;
    let used_percent = raw.used_percent?;
    let resets_at = DateTime::<Utc>::from_timestamp(raw.resets_at?, 0)?;
    Some(LimitWindow {
        kind,
        used_percent: used_percent.clamp(0.0, 100.0),
        window_minutes,
        resets_at: Some(resets_at),
    })
}

fn initialize_request() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": INITIALIZE_ID,
        "method": "initialize",
        "params": {
            "clientInfo": {
                "name": "magic-island",
                "version": env!("CARGO_PKG_VERSION"),
            }
        }
    })
}

fn initialized_notification() -> Value {
    json!({"jsonrpc": "2.0", "method": "initialized"})
}

fn rate_limits_request() -> Value {
    json!({"jsonrpc": "2.0", "id": RATE_LIMITS_ID, "method": "account/rateLimits/read"})
}

pub fn app_server_command(program: PathBuf, codex_home: PathBuf) -> ProbeCommand {
    ProbeCommand {
        program,
        args: vec!["app-server".to_string()],
        working_dir: std::env::temp_dir(),
        env: vec![(CODEX_HOME_VAR.to_string(), codex_home.into_os_string())],
    }
}

pub struct CodexLimits {
    home_var: &'static str,
    codex_home: PathBuf,
}

impl CodexLimits {
    pub fn new(home_var: &'static str, codex_home: PathBuf) -> CodexLimits {
        CodexLimits {
            home_var,
            codex_home,
        }
    }
}

impl LimitsProbe for CodexLimits {
    fn name(&self) -> &str {
        PROGRAM
    }

    fn command(&self) -> Option<ProbeCommand> {
        let program = find_program(
            PROGRAM,
            std::env::var_os("PATH"),
            std::env::var_os(self.home_var),
            |path| path.is_file(),
        )?;
        Some(app_server_command(program, self.codex_home.clone()))
    }

    fn requests(&self) -> Vec<String> {
        [
            initialize_request(),
            initialized_notification(),
            rate_limits_request(),
        ]
        .iter()
        .map(ToString::to_string)
        .collect()
    }

    fn is_answer(&self, line: &str) -> bool {
        is_rate_limits_answer(line)
    }

    fn parse(&self, line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
        parse_codex_limits(line)
    }
}

#[cfg(test)]
mod tests;
