use magic_island_domain::session::Provider;
use magic_island_island::Share;

pub fn claude_share(label: &str, usd: f64, tokens: u64) -> Share {
    share_of(Provider::Claude, label, usd, tokens)
}

pub fn opencode_share(label: &str, usd: f64, tokens: u64) -> Share {
    share_of(Provider::OpenCode, label, usd, tokens)
}

fn share_of(provider: Provider, label: &str, usd: f64, tokens: u64) -> Share {
    Share {
        label: label.to_string(),
        provider,
        usd,
        tokens,
    }
}
