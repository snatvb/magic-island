use super::{Entry, PriceTable};

const MODEL_ID_SEPARATORS: [char; 5] = ['-', '.', '/', '_', ':'];

impl PriceTable {
    pub fn family_of(&self, model_id: &str) -> Option<&str> {
        self.family_match(model_id).map(|(family, _entry)| family)
    }

    pub(super) fn family_match(&self, model_id: &str) -> Option<(&str, &Entry)> {
        self.families
            .iter()
            .filter(|(family, _target)| {
                model_id
                    .split(MODEL_ID_SEPARATORS)
                    .any(|token| lowercase_equals(token, family.as_str()))
            })
            .find_map(|(family, target)| {
                self.models
                    .get(target)
                    .map(|entry| (family.as_str(), entry))
            })
    }
}

fn lowercase_equals(token: &str, family: &str) -> bool {
    token
        .chars()
        .flat_map(char::to_lowercase)
        .eq(family.chars())
}
