use super::*;
use std::collections::BTreeSet;

#[test]
fn provider_serde_names_are_keys_and_names_are_distinct() {
    for provider in Provider::ALL {
        assert_eq!(
            serde_json::to_value(provider).unwrap(),
            serde_json::json!(provider.key())
        );
    }
    let keys: BTreeSet<&str> = Provider::ALL
        .iter()
        .map(|provider| provider.key())
        .collect();
    let names: BTreeSet<&str> = Provider::ALL
        .iter()
        .map(|provider| provider.name())
        .collect();
    assert_eq!(keys.len(), Provider::ALL.len());
    assert_eq!(names.len(), Provider::ALL.len());
}

#[test]
fn each_provider_says_whether_it_has_sessions_and_limits() {
    let rows = [
        (Provider::Claude, true, true),
        (Provider::OpenCode, true, false),
        (Provider::Codex, true, true),
        (Provider::Antigravity, false, true),
        (Provider::Grok, false, true),
    ];
    for (provider, sessions, limits) in rows {
        assert_eq!(
            provider.has_sessions(),
            sessions,
            "sessions of {}",
            provider.name()
        );
        assert_eq!(
            provider.has_limits(),
            limits,
            "limits of {}",
            provider.name()
        );
    }
}
