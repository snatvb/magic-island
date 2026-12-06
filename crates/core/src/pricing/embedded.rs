use std::collections::BTreeMap;

use super::{PriceFile, PriceTable};

impl PriceTable {
    pub fn embedded() -> PriceTable {
        let claude = parse_file(
            include_str!("../../prices/claude.json"),
            "prices/claude.json",
        );
        let openai = parse_file(
            include_str!("../../prices/openai.json"),
            "prices/openai.json",
        );
        merge(claude, openai)
    }
}

fn parse_file(json: &str, name: &str) -> PriceFile {
    serde_json::from_str(json).unwrap_or_else(|error| panic!("{name} must be valid: {error}"))
}

fn merge(mut base: PriceFile, extra: PriceFile) -> PriceTable {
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
