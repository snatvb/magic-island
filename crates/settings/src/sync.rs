use toml::Value;

pub const SYNC_PORT: u16 = 47615;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SyncSettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connect: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub accept: Vec<String>,
}

impl SyncSettings {
    pub fn read(value: &Value) -> SyncSettings {
        SyncSettings {
            name: value.get("name").and_then(machine_name),
            port: value.get("port").and_then(usable_port),
            connect: machine_names(value.get("connect")),
            accept: machine_names(value.get("accept")),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.connect.is_empty() && self.accept.is_empty()
    }

    pub fn port(&self) -> u16 {
        self.port.unwrap_or(SYNC_PORT)
    }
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
