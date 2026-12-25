use std::error::Error;
use std::fmt;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use magic_island_domain::period::UsagePeriod;
use magic_island_island::MachineLimits;
use magic_island_island::usage::UsageParts;
use magic_island_protocol::ViewSettings;
use magic_island_settings::{Choice, MachineIcon, SharedNews, is_machine_name};
use magic_island_update::{UpdateProgress, Version};

use crate::MachineState;
use crate::limits::{LimitsState, known_limits, limits_states};
use crate::usage::{UsageState, UsageWish};
use crate::view::ViewState;

#[cfg(test)]
mod tests;

pub const PROTOCOL_VERSION: u32 = 3;
pub const MAX_LINE_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Hello(Hello),
    View(Box<ViewSettings>),
    Shared(Box<SharedNews>),
    IconWanted(Option<MachineIcon>),
    NameWanted(Option<String>),
    UpdateWanted(Option<Version>),
    UpdateState(Option<UpdateProgress>),
    UsageWanted(UsagePeriod),
    Limits(Vec<MachineLimits>),
    State(Box<MachineState>),
    Usage(Box<UsageParts>),
    Ping,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hello {
    pub version: u32,
    pub name: String,
    pub icon: MachineIcon,
    pub takes_icon: bool,
    pub takes_name: bool,
    pub app: Option<Version>,
    pub takes_update: bool,
    pub update: Option<UpdateProgress>,
}

impl Hello {
    pub fn new(name: &str, icon: MachineIcon) -> Hello {
        Hello {
            version: PROTOCOL_VERSION,
            name: name.trim().to_string(),
            icon,
            takes_icon: true,
            takes_name: true,
            ..Hello::default()
        }
    }
}

#[derive(Debug)]
pub enum MessageError {
    TooLong,
    Unreadable(serde_json::Error),
}

impl fmt::Display for MessageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MessageError::TooLong => write!(f, "message is longer than {MAX_LINE_BYTES} bytes"),
            MessageError::Unreadable(error) => write!(
                f,
                "unreadable message: {:?} error at column {}",
                error.classify(),
                error.column()
            ),
        }
    }
}

impl Error for MessageError {}

impl Message {
    pub fn to_line(&self) -> Result<String, MessageError> {
        let mut line = match self {
            Message::Hello(hello) => json_of(&Body::Hello(HelloState::of(hello))),
            Message::View(view) => json_of(&Body::View(ViewState::of(view))),
            Message::Shared(news) => json_of(&Body::Shared(news.clone())),
            Message::IconWanted(icon) => json_of(&Body::IconWanted(IconWish::of(*icon))),
            Message::NameWanted(name) => json_of(&Body::NameWanted(NameWish {
                name: name.as_deref().into(),
            })),
            Message::UpdateWanted(version) => json_of(&Body::UpdateWanted(UpdateWish {
                version: json_version(*version),
            })),
            Message::UpdateState(progress) => json_of(&Body::UpdateState(json_progress(*progress))),
            Message::UsageWanted(period) => {
                json_of(&Body::UsageWanted(UsageWish { period: *period }))
            }
            Message::Limits(limits) => json_of(&Body::Limits(limits_states(limits))),
            Message::State(state) => json_of(&Body::State(state.as_ref())),
            Message::Usage(parts) => json_of(&Body::Usage(UsageState::of(parts))),
            Message::Ping => Ok(String::new()),
        }?;
        check_length(&line)?;
        line.push('\n');
        Ok(line)
    }

    pub fn from_line(line: &str) -> Result<Message, MessageError> {
        let content = without_line_break(line);
        check_length(content)?;
        if content.trim().is_empty() {
            return Ok(Message::Ping);
        }
        let body: Body<Box<MachineState>> =
            serde_json::from_str(content).map_err(MessageError::Unreadable)?;
        Ok(match body {
            Body::Hello(hello) => Message::Hello(hello.into_hello()),
            Body::View(view) => Message::View(Box::new(view.into_view())),
            Body::Shared(news) => Message::Shared(news),
            Body::IconWanted(wish) => Message::IconWanted(icon_of(&wish.icon)),
            Body::NameWanted(wish) => Message::NameWanted(name_of(&wish.name)),
            Body::UpdateWanted(wish) => Message::UpdateWanted(version_of(&wish.version)),
            Body::UpdateState(progress) => Message::UpdateState(UpdateProgress::of_json(&progress)),
            Body::UsageWanted(wish) => Message::UsageWanted(wish.period),
            Body::Limits(states) => Message::Limits(known_limits(states)),
            Body::State(state) => Message::State(state),
            Body::Usage(usage) => Message::Usage(Box::new(usage.into_known_parts())),
        })
    }
}

fn json_of(body: &Body<&MachineState>) -> Result<String, MessageError> {
    serde_json::to_string(body).map_err(MessageError::Unreadable)
}

fn without_line_break(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

fn check_length(content: &str) -> Result<(), MessageError> {
    if content.len() > MAX_LINE_BYTES {
        return Err(MessageError::TooLong);
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Body<State> {
    Hello(HelloState),
    View(ViewState),
    Shared(Box<SharedNews>),
    IconWanted(IconWish),
    NameWanted(NameWish),
    UpdateWanted(UpdateWish),
    UpdateState(serde_json::Value),
    UsageWanted(UsageWish),
    Limits(Vec<LimitsState>),
    State(State),
    Usage(UsageState),
}

#[derive(Serialize, Deserialize)]
struct HelloState {
    version: u32,
    #[serde(deserialize_with = "machine_name")]
    name: String,
    #[serde(default)]
    icon: serde_json::Value,
    #[serde(default)]
    takes_icon: bool,
    #[serde(default)]
    takes_name: bool,
    #[serde(default)]
    app: serde_json::Value,
    #[serde(default)]
    takes_update: serde_json::Value,
    #[serde(default)]
    update: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
struct IconWish {
    icon: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
struct NameWish {
    #[serde(default)]
    name: serde_json::Value,
}

#[derive(Serialize, Deserialize)]
struct UpdateWish {
    #[serde(default)]
    version: serde_json::Value,
}

impl IconWish {
    fn of(icon: Option<MachineIcon>) -> IconWish {
        IconWish {
            icon: icon.map(Choice::word).into(),
        }
    }
}

impl HelloState {
    fn of(hello: &Hello) -> HelloState {
        HelloState {
            version: hello.version,
            name: hello.name.clone(),
            icon: hello.icon.word().into(),
            takes_icon: hello.takes_icon,
            takes_name: hello.takes_name,
            app: json_version(hello.app),
            takes_update: hello.takes_update.into(),
            update: json_progress(hello.update),
        }
    }

    fn into_hello(self) -> Hello {
        Hello {
            version: self.version,
            name: self.name,
            icon: icon_of(&self.icon).unwrap_or_default(),
            takes_icon: self.takes_icon,
            takes_name: self.takes_name,
            app: version_of(&self.app),
            takes_update: self.takes_update.as_bool().unwrap_or_default(),
            update: UpdateProgress::of_json(&self.update),
        }
    }
}

fn icon_of(word: &serde_json::Value) -> Option<MachineIcon> {
    word.as_str().and_then(MachineIcon::of_word)
}

fn json_version(version: Option<Version>) -> serde_json::Value {
    version.map(|version| version.to_string()).into()
}

fn version_of(value: &serde_json::Value) -> Option<Version> {
    Version::parse(value.as_str()?)
}

fn json_progress(progress: Option<UpdateProgress>) -> serde_json::Value {
    progress.map(UpdateProgress::to_json).into()
}

fn name_of(value: &serde_json::Value) -> Option<String> {
    usable_name(value.as_str()?)
}

fn usable_name(raw: &str) -> Option<String> {
    is_machine_name(raw).then(|| raw.trim().to_string())
}

fn machine_name<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let raw = String::deserialize(deserializer)?;
    usable_name(&raw).ok_or_else(|| D::Error::custom("not a machine name"))
}
