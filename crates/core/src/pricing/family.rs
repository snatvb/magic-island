use super::{Entry, PriceTable};

const MODEL_ID_SEPARATORS: [char; 5] = ['-', '.', '/', '_', ':'];

impl PriceTable {
    pub fn family_of(&self, model_id: &str) -> Option<&str> {
        self.family_match(model_id).map(|(family, _entry)| family)
    }

    pub(super) fn family_match(&self, model_id: &str) -> Option<(&str, &Entry)> {
        let lowered = model_id.to_lowercase();
        let tokens: Vec<&str> = lowered.split(MODEL_ID_SEPARATORS).collect();
        self.families
            .iter()
            .filter(|(family, _target)| tokens.contains(&family.as_str()))
            .find_map(|(family, target)| {
                self.models
                    .get(target)
                    .map(|entry| (family.as_str(), entry))
            })
    }
}
