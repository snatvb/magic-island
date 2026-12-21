use std::ffi::OsString;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use magic_island_domain::agent::{LimitsProbe, ProbeCommand};
use magic_island_domain::limits::{LimitKind, LimitWindow, LimitsError};
use serde::Deserialize;
use serde_json::Value;

mod program;
pub use program::antigravity_program;

const PROGRAM_NAME: &str = "agy";
const SUCCESS_STATUS: &str = "SUCCESS";
const USAGE_LOG_FILE: &str = "magic-island-agy-usage.log";
const DISABLE_AUTO_UPDATE_VAR: &str = "AGY_CLI_DISABLE_AUTO_UPDATE";
const GEMINI_NAME_PREFIX: &str = "gemini";
const GEMINI_BUCKET_PREFIX: &str = "gemini-";
const THIRD_PARTY_BUCKET_PREFIX: &str = "3p-";
const THIRD_PARTY_GROUP: &str = "Claude and GPT";
const MODELS_SUFFIX: &str = " models";
const NO_USABLE_QUOTA: &str = "no usable quota";
const SIGN_IN_MARKER: &str = "please sign in";
const USAGE_ARGUMENT_MARKER: &str = "unexpected argument \"usage\"";
const SIGN_IN_MESSAGE: &str = "Not signed in. Run the Antigravity CLI (agy) once to sign in.";
const UPDATE_MESSAGE: &str = "Update the Antigravity CLI to 1.5.22 or newer.";

#[derive(Deserialize)]
struct Answer {
    status: String,
    command: Command,
}

#[derive(Deserialize)]
struct Command {
    data: Usage,
}

#[derive(Deserialize)]
struct Usage {
    groups: Vec<Group>,
}

#[derive(Deserialize)]
struct Group {
    name: Option<String>,
    #[serde(default)]
    buckets: Vec<Bucket>,
}

#[derive(Deserialize)]
struct Bucket {
    id: Option<String>,
    window: Option<String>,
    remaining_fraction: Option<f64>,
    reset_time: Option<String>,
}

#[derive(Clone, Copy)]
enum Span {
    FiveHour,
    Weekly,
}

impl Span {
    fn of(window: &str) -> Option<Span> {
        match window {
            "5h" => Some(Span::FiveHour),
            "weekly" => Some(Span::Weekly),
            _ => None,
        }
    }

    fn minutes(self) -> u32 {
        match self {
            Span::FiveHour => LimitKind::FiveHour.minutes(),
            Span::Weekly => LimitKind::SevenDay.minutes(),
        }
    }

    fn kind(self, family: &Family) -> LimitKind {
        match (self, family) {
            (Span::FiveHour, Family::Gemini) => LimitKind::FiveHour,
            (Span::Weekly, Family::Gemini) => LimitKind::SevenDay,
            (Span::FiveHour, Family::Models(name)) => LimitKind::FiveHourModel(name.clone()),
            (Span::Weekly, Family::Models(name)) => LimitKind::SevenDayModel(name.clone()),
        }
    }
}

enum Family {
    Gemini,
    Models(String),
}

pub fn parse_antigravity_usage(line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
    let answer: Answer = serde_json::from_str(line)
        .map_err(|err| LimitsError::new(format!("not valid json: {err}")))?;
    if answer.status != SUCCESS_STATUS {
        return Err(LimitsError::new(format!("status {}", answer.status)));
    }
    let mut gemini = Vec::new();
    let mut models = Vec::new();
    for group in &answer.command.data.groups {
        for (family, window) in group_windows(group) {
            match family {
                Family::Gemini => gemini.push(window),
                Family::Models(_) => models.push(window),
            }
        }
    }
    gemini.sort_by(|a: &LimitWindow, b| a.kind.cmp(&b.kind));
    gemini.extend(models);
    if gemini.is_empty() {
        return Err(LimitsError::new(NO_USABLE_QUOTA));
    }
    Ok(gemini)
}

fn group_windows(group: &Group) -> Vec<(Family, LimitWindow)> {
    let mut windows: Vec<(Family, LimitWindow)> = group
        .buckets
        .iter()
        .filter_map(|bucket| bucket_window(group, bucket))
        .collect();
    windows.sort_by_key(|(_, window)| window.window_minutes);
    windows
}

fn bucket_window(group: &Group, bucket: &Bucket) -> Option<(Family, LimitWindow)> {
    let span = Span::of(bucket.window.as_deref()?)?;
    let remaining_fraction = bucket
        .remaining_fraction
        .filter(|fraction| fraction.is_finite())?;
    let family = family_of(group, bucket)?;
    let window = LimitWindow {
        kind: span.kind(&family),
        used_percent: ((1.0 - remaining_fraction) * 100.0).clamp(0.0, 100.0),
        window_minutes: span.minutes(),
        resets_at: bucket.reset_time.as_deref().and_then(reset_instant),
    };
    Some((family, window))
}

fn family_of(group: &Group, bucket: &Bucket) -> Option<Family> {
    match group_name(group) {
        Some(name) if name.to_ascii_lowercase().starts_with(GEMINI_NAME_PREFIX) => {
            Some(Family::Gemini)
        }
        Some(name) => Some(Family::Models(model_group_name(name))),
        None => unnamed_family(bucket),
    }
}

fn group_name(group: &Group) -> Option<&str> {
    group
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn unnamed_family(bucket: &Bucket) -> Option<Family> {
    let id = bucket.id.as_deref()?;
    if id.starts_with(GEMINI_BUCKET_PREFIX) {
        Some(Family::Gemini)
    } else if id.starts_with(THIRD_PARTY_BUCKET_PREFIX) {
        Some(Family::Models(THIRD_PARTY_GROUP.to_string()))
    } else {
        None
    }
}

fn model_group_name(name: &str) -> String {
    let without_suffix = if name.to_ascii_lowercase().ends_with(MODELS_SUFFIX) {
        &name[..name.len() - MODELS_SUFFIX.len()]
    } else {
        name
    };
    without_suffix.trim_end().to_string()
}

fn reset_instant(reset_time: &str) -> Option<DateTime<Utc>> {
    let instant = DateTime::parse_from_rfc3339(reset_time)
        .ok()?
        .with_timezone(&Utc);
    (instant > DateTime::UNIX_EPOCH).then_some(instant)
}

pub struct AntigravityLimits {
    program: PathBuf,
}

impl AntigravityLimits {
    pub fn new(program: PathBuf) -> AntigravityLimits {
        AntigravityLimits { program }
    }
}

fn usage_log_file() -> PathBuf {
    std::env::temp_dir().join(USAGE_LOG_FILE)
}

impl LimitsProbe for AntigravityLimits {
    fn name(&self) -> &str {
        PROGRAM_NAME
    }

    fn command(&self) -> Option<ProbeCommand> {
        Some(ProbeCommand {
            program: self.program.clone(),
            args: vec![
                "--log-file".to_string(),
                usage_log_file().to_string_lossy().into_owned(),
                "usage".to_string(),
                "--json".to_string(),
            ],
            working_dir: std::env::temp_dir(),
            env: vec![(DISABLE_AUTO_UPDATE_VAR.to_string(), OsString::from("true"))],
        })
    }

    fn requests(&self) -> Vec<String> {
        Vec::new()
    }

    fn is_answer(&self, line: &str) -> bool {
        serde_json::from_str::<Value>(line)
            .is_ok_and(|value| value.get("status").is_some_and(Value::is_string))
    }

    fn parse(&self, line: &str) -> Result<Vec<LimitWindow>, LimitsError> {
        parse_antigravity_usage(line)
    }

    fn explain(&self, stderr: &str) -> Option<String> {
        if stderr.to_ascii_lowercase().contains(SIGN_IN_MARKER) {
            Some(SIGN_IN_MESSAGE.to_string())
        } else if stderr.contains(USAGE_ARGUMENT_MARKER) {
            Some(UPDATE_MESSAGE.to_string())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests;
