use std::ffi::OsString;
use std::path::PathBuf;

use chrono::{DateTime, TimeDelta, Utc};
use magic_island_domain::agent::{LimitsProbe, ProbeCommand};
use magic_island_domain::limits::{LimitKind, LimitWindow, LimitsError};
use serde_json::{Value, json};

mod program;
pub use program::grok_program;

const PROGRAM_NAME: &str = "grok";
const DISABLE_AUTOUPDATER_VAR: &str = "GROK_DISABLE_AUTOUPDATER";
const INITIALIZE_ID: u64 = 1;
const USAGE_ID: u64 = 2;
const USAGE_METHOD: &str = "_x.ai/account/usage";
const PROTOCOL_VERSION: u64 = 1;
const METHOD_NOT_FOUND: i64 = -32601;
const NO_LOGIN_DATA: &str = "noLogin";
const PLAN_USAGE_KIND: &str = "planUsage";
const MANAGED_BY_TEAM_KIND: &str = "managedByTeam";
const WEEKLY_PERIOD: &str = "weekly";
const MONTHLY_PERIOD: &str = "monthly";
const WEEKLY_RESET_WITH_CLOCK_SLACK: TimeDelta = TimeDelta::days(8);
const NO_USAGE: &str = "no usage in the answer";
const NO_USAGE_PERCENT: &str = "no usage percentage";
const MANAGED_BY_TEAM: &str = "Limits are managed by your team.";
const NOT_SIGNED_IN: &str = "Not signed in. Run grok login.";
const UPDATE_GROK: &str = "Update Grok Build: grok update --channel unified";
const UNKNOWN_ERROR: &str = "unknown error";

pub fn parse_grok_usage(line: &str, now: DateTime<Utc>) -> Result<Vec<LimitWindow>, LimitsError> {
    let answer: Value = serde_json::from_str(line)
        .map_err(|err| LimitsError::new(format!("not valid json: {err}")))?;
    if let Some(error) = answer.get("error").filter(|error| !error.is_null()) {
        return Err(rpc_error(error));
    }
    let usage = answer
        .get("result")
        .filter(|result| !result.is_null())
        .ok_or_else(|| LimitsError::new(NO_USAGE))?;
    Ok(vec![plan_usage_window(usage, now)?])
}

fn rpc_error(error: &Value) -> LimitsError {
    if error.get("data").and_then(Value::as_str) == Some(NO_LOGIN_DATA) {
        return LimitsError::reported(NOT_SIGNED_IN);
    }
    if error.get("code").and_then(Value::as_i64) == Some(METHOD_NOT_FOUND) {
        return LimitsError::reported(UPDATE_GROK);
    }
    error
        .get("message")
        .and_then(Value::as_str)
        .map_or_else(|| LimitsError::new(UNKNOWN_ERROR), LimitsError::reported)
}

fn plan_usage_window(usage: &Value, now: DateTime<Utc>) -> Result<LimitWindow, LimitsError> {
    let kind = usage
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| LimitsError::new(NO_USAGE))?;
    match kind {
        PLAN_USAGE_KIND => plan_window(usage, now),
        MANAGED_BY_TEAM_KIND => Err(LimitsError::reported(MANAGED_BY_TEAM)),
        other => Err(LimitsError::reported(format!(
            "This login has no plan limits ({other})."
        ))),
    }
}

fn plan_window(usage: &Value, now: DateTime<Utc>) -> Result<LimitWindow, LimitsError> {
    let used_percent = usage
        .get("usedPercent")
        .and_then(Value::as_f64)
        .ok_or_else(|| LimitsError::new(NO_USAGE_PERCENT))?;
    let resets_at = reset_instant(usage.get("resetsAtMs"));
    let kind = match usage.get("period") {
        None | Some(Value::Null) => unnamed_period_limit(resets_at, now),
        Some(period) => named_period_limit(period)?,
    };
    Ok(LimitWindow {
        window_minutes: kind.minutes(),
        kind,
        used_percent: used_percent.clamp(0.0, 100.0),
        resets_at,
    })
}

// Free plans name no period: one account resets weekly, another was seen resetting monthly.
fn unnamed_period_limit(resets_at: Option<DateTime<Utc>>, now: DateTime<Utc>) -> LimitKind {
    match resets_at {
        Some(at) if at - now <= WEEKLY_RESET_WITH_CLOCK_SLACK => LimitKind::SevenDay,
        _ => LimitKind::Month,
    }
}

fn named_period_limit(period: &Value) -> Result<LimitKind, LimitsError> {
    match period.as_str() {
        Some(WEEKLY_PERIOD) => Ok(LimitKind::SevenDay),
        Some(MONTHLY_PERIOD) => Ok(LimitKind::Month),
        Some(other) => Err(unknown_period(other)),
        None => Err(unknown_period(&period.to_string())),
    }
}

fn unknown_period(period: &str) -> LimitsError {
    LimitsError::new(format!("unknown period {period}"))
}

fn reset_instant(reset_ms: Option<&Value>) -> Option<DateTime<Utc>> {
    reset_ms
        .and_then(Value::as_i64)
        .filter(|millis| *millis > 0)
        .and_then(DateTime::<Utc>::from_timestamp_millis)
}

fn is_usage_answer(line: &str) -> bool {
    serde_json::from_str::<Value>(line)
        .is_ok_and(|value| value.get("id").and_then(Value::as_u64) == Some(USAGE_ID))
}

fn initialize_request() -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": INITIALIZE_ID,
        "method": "initialize",
        "params": {
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {},
            "clientInfo": {
                "name": "magic-island",
                "version": env!("CARGO_PKG_VERSION"),
            }
        }
    })
}

fn usage_request() -> Value {
    json!({"jsonrpc": "2.0", "id": USAGE_ID, "method": USAGE_METHOD, "params": {}})
}

pub struct GrokLimits {
    program: PathBuf,
}

impl GrokLimits {
    pub fn new(program: PathBuf) -> GrokLimits {
        GrokLimits { program }
    }
}

impl LimitsProbe for GrokLimits {
    fn name(&self) -> &str {
        PROGRAM_NAME
    }

    fn command(&self) -> Option<ProbeCommand> {
        Some(ProbeCommand {
            program: self.program.clone(),
            args: vec![
                "agent".to_string(),
                "--no-leader".to_string(),
                "stdio".to_string(),
            ],
            working_dir: std::env::temp_dir(),
            env: vec![(DISABLE_AUTOUPDATER_VAR.to_string(), OsString::from("1"))],
        })
    }

    fn requests(&self) -> Vec<String> {
        [initialize_request(), usage_request()]
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    fn is_answer(&self, line: &str) -> bool {
        is_usage_answer(line)
    }

    fn parse(&self, line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
        parse_grok_usage(line, Utc::now())
    }
}

#[cfg(test)]
mod tests;
