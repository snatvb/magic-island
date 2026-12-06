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
