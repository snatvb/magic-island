use std::collections::BTreeMap;

use super::{PriceFile, PriceTable};

impl PriceTable {
    pub fn embedded() -> PriceTable {
        let claude = parse_file(include_str!("../prices/claude.json"), "claude");
        let openai = parse_file(include_str!("../prices/openai.json"), "openai");
        merge(claude, "claude", openai, "openai")
    }
}

fn parse_file(json: &str, name: &str) -> PriceFile {
    serde_json::from_str(json).unwrap_or_else(|error| panic!("{name} must be valid: {error}"))
}

fn merge(mut base: PriceFile, base_name: &str, extra: PriceFile, extra_name: &str) -> PriceTable {
    let mut origin = BTreeMap::new();
    for model in base.models.keys() {
        origin.insert(model.clone(), base_name.to_string());
    }
    for model in extra.models.keys() {
        origin.insert(model.clone(), extra_name.to_string());
    }
    extend_unique("model", &mut base.models, extra.models);
    extend_unique("family", &mut base.families, extra.families);
    for model in extra.free {
        assert!(
            !base.free.contains(&model),
            "free model {model} is in both price files"
        );
        base.free.push(model);
    }
    PriceTable {
        models: base.models,
        families: base.families,
        free: base.free,
        overrides: BTreeMap::new(),
        groups: crate::ModelGroups::default(),
        origin,
    }
}

fn extend_unique<V>(kind: &str, into: &mut BTreeMap<String, V>, from: BTreeMap<String, V>) {
    for (key, value) in from {
        assert!(
            !into.contains_key(&key),
            "{kind} {key} is in both price files"
        );
        into.insert(key, value);
    }
}

#[cfg(test)]
mod tests;
