#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    Claude,
    OpenCode,
}

impl Provider {
    pub const ALL: [Provider; 2] = [Provider::Claude, Provider::OpenCode];
}

// Fails to build when a variant is missing from ALL.
const _: () = match Provider::Claude {
    Provider::Claude | Provider::OpenCode => (),
};

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::OpenCode => "OpenCode",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::OpenCode => "opencode",
        }
    }
}

#[cfg(test)]
mod tests;
