use std::ffi::OsString;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use magic_island_core::agent::{LimitsProbe, ProbeCommand};
use magic_island_core::limits::{LimitKind, LimitWindow, LimitsError};
use serde::Deserialize;

const FIVE_HOUR_MINUTES: u32 = 300;
const SEVEN_DAY_MINUTES: u32 = 10080;

pub const USAGE_REQUEST: &str =
    r#"{"type":"control_request","request_id":"u1","request":{"subtype":"get_usage"}}"#;

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "type")]
    kind: Option<String>,
    response: Option<RawEnvelope>,
}

#[derive(Deserialize)]
struct RawEnvelope {
    subtype: Option<String>,
    response: Option<RawPayload>,
}

#[derive(Deserialize)]
struct RawPayload {
    rate_limits: Option<RawRateLimits>,
}

#[derive(Deserialize)]
struct RawRateLimits {
    five_hour: Option<RawWindow>,
    seven_day: Option<RawWindow>,
    seven_day_opus: Option<RawWindow>,
    seven_day_sonnet: Option<RawWindow>,
    model_scoped: Option<Vec<RawScoped>>,
}

#[derive(Deserialize)]
struct RawWindow {
    utilization: Option<f64>,
    resets_at: Option<String>,
}

#[derive(Deserialize)]
struct RawScoped {
    display_name: Option<String>,
    utilization: Option<f64>,
    resets_at: Option<String>,
}

pub fn is_control_response(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line).is_ok_and(|value| {
        value
            .get("type")
            .is_some_and(|kind| kind.as_str() == Some("control_response"))
    })
}

pub fn parse_claude_usage(line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
    let raw: Raw = serde_json::from_str(line)
        .map_err(|err| LimitsError::new(format!("not valid json: {err}")))?;
    if raw.kind.as_deref() != Some("control_response") {
        return Err(LimitsError::new("not a control response"));
    }
    let envelope = raw
        .response
        .ok_or_else(|| LimitsError::new("no response"))?;
    if envelope.subtype.as_deref() != Some("success") {
        return Err(LimitsError::new("response is not a success"));
    }
    let payload = envelope
        .response
        .ok_or_else(|| LimitsError::new("no payload"))?;
    let limits = payload
        .rate_limits
        .ok_or_else(|| LimitsError::new("no rate_limits"))?;

    let mut windows = Vec::new();
    push(
        &mut windows,
        LimitKind::FiveHour,
        FIVE_HOUR_MINUTES,
        limits.five_hour,
    );
    push(
        &mut windows,
        LimitKind::SevenDay,
        SEVEN_DAY_MINUTES,
        limits.seven_day,
    );
    push(
        &mut windows,
        LimitKind::SevenDayModel("opus".to_string()),
        SEVEN_DAY_MINUTES,
        limits.seven_day_opus,
    );
    push(
        &mut windows,
        LimitKind::SevenDayModel("sonnet".to_string()),
        SEVEN_DAY_MINUTES,
        limits.seven_day_sonnet,
    );
    for item in limits.model_scoped.unwrap_or_default() {
        if let Some(display_name) = item.display_name {
            push(
                &mut windows,
                LimitKind::SevenDayModel(display_name.to_lowercase()),
                SEVEN_DAY_MINUTES,
                Some(RawWindow {
                    utilization: item.utilization,
                    resets_at: item.resets_at,
                }),
            );
        }
    }
    windows.sort_by_key(|window| window.kind.clone());
    Ok(windows)
}

fn push(
    windows: &mut Vec<LimitWindow>,
    kind: LimitKind,
    window_minutes: u32,
    raw: Option<RawWindow>,
) {
    if windows.iter().any(|window| window.kind == kind) {
        return;
    }
    if let Some(raw) = raw
        && let Some(resets_at) = raw.resets_at.as_deref()
        && let Ok(resets_at) = DateTime::parse_from_rfc3339(resets_at)
    {
        windows.push(LimitWindow {
            used_percent: raw.utilization.unwrap_or(0.0).clamp(0.0, 100.0),
            kind,
            window_minutes,
            resets_at: resets_at.with_timezone(&Utc),
        });
    }
}

pub fn find_claude(
    path_var: Option<OsString>,
    user_profile: Option<OsString>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let file_name = claude_file_name();
    for dir in std::env::split_paths(path_var.as_deref().unwrap_or_default()) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(&file_name);
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    let profile = user_profile.filter(|value| !value.is_empty())?;
    let candidate = PathBuf::from(profile)
        .join(".local")
        .join("bin")
        .join(&file_name);
    exists(&candidate).then_some(candidate)
}

fn claude_file_name() -> String {
    format!("claude{}", std::env::consts::EXE_SUFFIX)
}

pub fn usage_command(program: PathBuf, working_dir: PathBuf) -> ProbeCommand {
    ProbeCommand {
        program,
        args: [
            "--print",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--tools",
            "",
        ]
        .map(String::from)
        .to_vec(),
        working_dir,
    }
}

pub struct ClaudeLimits {
    home_var: &'static str,
}

impl ClaudeLimits {
    pub fn new(home_var: &'static str) -> ClaudeLimits {
        ClaudeLimits { home_var }
    }
}

impl LimitsProbe for ClaudeLimits {
    fn name(&self) -> &str {
        "claude"
    }

    fn command(&self) -> Option<ProbeCommand> {
        let program = find_claude(
            std::env::var_os("PATH"),
            std::env::var_os(self.home_var),
            |path| path.is_file(),
        )?;
        Some(usage_command(program, std::env::temp_dir()))
    }

    fn requests(&self) -> Vec<String> {
        vec![USAGE_REQUEST.to_string()]
    }

    fn is_answer(&self, line: &str) -> bool {
        is_control_response(line)
    }

    fn parse(&self, line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
        parse_claude_usage(line)
    }
}

#[cfg(test)]
mod tests;
