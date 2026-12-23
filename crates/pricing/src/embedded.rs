use std::collections::BTreeMap;

use super::{PriceFile, PriceTable};

const PRICE_FILES: [(&str, &str); 4] = [
    ("claude", include_str!("../prices/claude.json")),
    ("openai", include_str!("../prices/openai.json")),
    ("gemini", include_str!("../prices/gemini.json")),
    ("grok", include_str!("../prices/grok.json")),
];

impl PriceTable {
    pub fn embedded() -> PriceTable {
        let mut merged = PriceFile {
            models: BTreeMap::new(),
            families: BTreeMap::new(),
            free: Vec::new(),
        };
        let mut origin = BTreeMap::new();
        for (name, json) in PRICE_FILES {
            let file = parse_file(json, name);
            for model in file.models.keys() {
                origin.insert(model.clone(), name.to_string());
            }
            merge_into(&mut merged, file);
        }
        PriceTable {
            models: merged.models,
            families: merged.families,
            free: merged.free,
            overrides: BTreeMap::new(),
            groups: crate::ModelGroups::default(),
            origin,
        }
    }
}

fn parse_file(json: &str, name: &str) -> PriceFile {
    serde_json::from_str(json).unwrap_or_else(|error| panic!("{name} must be valid: {error}"))
}

fn merge_into(base: &mut PriceFile, extra: PriceFile) {
    extend_unique("model", &mut base.models, extra.models);
    extend_unique("family", &mut base.families, extra.families);
    for model in extra.free {
        assert!(
            !base.free.contains(&model),
            "free model {model} is in two price files"
        );
        base.free.push(model);
    }
}

fn extend_unique<V>(kind: &str, into: &mut BTreeMap<String, V>, from: BTreeMap<String, V>) {
    for (key, value) in from {
        assert!(
            !into.contains_key(&key),
            "{kind} {key} is in two price files"
        );
        into.insert(key, value);
    }
}

#[cfg(test)]
mod tests;
