use toml::{Table, Value};

use super::choice::serialize_optional_choice;
use super::lenient::lenient_optional_choice;
use super::{Choice, MachineIcon, Settings, is_false};

pub const SYNC_PORT: u16 = 47615;

const MAX_NAME_CHARS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SyncSettings {
    #[serde(skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "lenient_optional_choice",
        serialize_with = "serialize_optional_choice"
    )]
    pub icon: Option<MachineIcon>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connect: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accept: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub incoming: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub share_settings: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub share_prices: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddMachineError {
    Empty,
    NotAMachineName,
    AlreadyListed,
}

impl Default for SyncSettings {
    fn default() -> SyncSettings {
        SyncSettings {
            enabled: true,
            name: None,
            icon: None,
            port: None,
            connect: Vec::new(),
            accept: Vec::new(),
            incoming: false,
            share_settings: false,
            share_prices: false,
        }
    }
}

impl SyncSettings {
    pub fn read(value: &Value) -> SyncSettings {
        let is_on = |key| value.get(key).and_then(Value::as_bool).unwrap_or(false);
        let mut sync = SyncSettings {
            enabled: value
                .get("enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            name: value.get("name").and_then(machine_name),
            icon: MachineIcon::read(value.get("icon")),
            port: value.get("port").and_then(usable_port),
            connect: machine_names(value.get("connect")),
            accept: machine_names(value.get("accept")),
            incoming: false,
            share_settings: is_on("share_settings"),
            share_prices: is_on("share_prices"),
        };
        sync.remember_incoming(is_on("incoming"));
        sync
    }

    fn remember_incoming(&mut self, on: bool) {
        self.incoming = on && self.is_empty();
    }

    pub fn is_empty(&self) -> bool {
        self.connect.is_empty() && self.accept.is_empty()
    }

    pub fn is_on(&self) -> bool {
        self.enabled && !self.is_empty()
    }

    pub fn port(&self) -> u16 {
        self.port.unwrap_or(SYNC_PORT)
    }

    pub fn usable_name(&self) -> Option<&str> {
        self.name.as_deref().filter(|name| is_machine_name(name))
    }

    pub fn shown_icon(&self) -> MachineIcon {
        self.icon.unwrap_or(if cfg!(target_os = "macos") {
            MachineIcon::Laptop
        } else {
            MachineIcon::Desktop
        })
    }

    pub fn machines(&self) -> Vec<String> {
        let mut machines: Vec<String> = Vec::new();
        for name in self.connect.iter().chain(&self.accept) {
            if !is_listed(&machines, name) {
                machines.push(name.clone());
            }
        }
        machines
    }

    pub fn connects_to(&self, name: &str) -> bool {
        is_listed(&self.connect, name)
    }

    pub fn add_machine(&mut self, text: &str) -> Result<(), AddMachineError> {
        let name = text.trim();
        if name.is_empty() {
            return Err(AddMachineError::Empty);
        }
        if !name.chars().all(is_host_char) {
            return Err(AddMachineError::NotAMachineName);
        }
        if is_listed(&self.connect, name) || is_listed(&self.accept, name) {
            return Err(AddMachineError::AlreadyListed);
        }
        if self.accepts_incoming() {
            self.accept.push(name.to_string());
        }
        self.connect.push(name.to_string());
        self.incoming = false;
        Ok(())
    }

    pub fn remove_machine(&mut self, name: &str) {
        let accepted_incoming = self.accepts_incoming();
        self.connect.retain(|listed| !is_same_machine(listed, name));
        self.accept.retain(|listed| !is_same_machine(listed, name));
        self.remember_incoming(accepted_incoming);
    }

    pub fn accepts_incoming(&self) -> bool {
        self.incoming || !self.accept.is_empty()
    }

    pub fn set_incoming(&mut self, on: bool) {
        if on {
            self.accept = self.machines();
        } else {
            self.connect = self.machines();
            self.accept.clear();
        }
        self.remember_incoming(on);
    }
}

pub fn with_sync(text: &str, sync: &SyncSettings) -> Option<String> {
    Settings::from_toml(text).ok()?;
    let mut table: Table = toml::from_str(text).ok()?;
    if *sync == SyncSettings::default() {
        table.remove("sync");
    } else {
        table.insert("sync".to_string(), Value::try_from(sync).ok()?);
    }
    toml::to_string(&table).ok()
}

pub fn is_machine_name(name: &str) -> bool {
    let name = name.trim();
    let fits = (1..=MAX_NAME_CHARS).contains(&name.chars().count());
    let forbidden = |letter: char| letter.is_control() || letter == '/';
    fits && !name.contains(forbidden)
}

pub fn is_same_machine(name: &str, other: &str) -> bool {
    name.trim().to_lowercase() == other.trim().to_lowercase()
}

fn is_listed(names: &[String], name: &str) -> bool {
    names.iter().any(|listed| is_same_machine(listed, name))
}

fn is_host_char(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '.' | '-' | '_')
}

fn is_true(value: &bool) -> bool {
    *value
}

fn machine_name(value: &Value) -> Option<String> {
    let name = value.as_str()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

fn usable_port(value: &Value) -> Option<u16> {
    let port = u16::try_from(value.as_integer()?).ok()?;
    (port != 0).then_some(port)
}

fn machine_names(value: Option<&Value>) -> Vec<String> {
    let mut names = Vec::new();
    for name in value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(machine_name)
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}
