macro_rules! providers {
    ($($variant:ident),+) => {
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
        )]
        #[serde(rename_all = "lowercase")]
        pub enum Provider {
            $($variant),+
        }

        impl Provider {
            pub const ALL: [Provider; [$(Provider::$variant),+].len()] = [$(Provider::$variant),+];
        }
    };
}

providers!(Claude, OpenCode, Codex, Antigravity);

impl Provider {
    pub const fn name(self) -> &'static str {
        match self {
            Provider::Claude => "Claude",
            Provider::OpenCode => "OpenCode",
            Provider::Codex => "Codex",
            Provider::Antigravity => "Antigravity",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Provider::Claude => "claude",
            Provider::OpenCode => "opencode",
            Provider::Codex => "codex",
            Provider::Antigravity => "antigravity",
        }
    }
}

#[cfg(test)]
mod tests;
