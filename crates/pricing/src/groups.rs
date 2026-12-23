use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod difference_tests;

use super::{PriceOverride, PriceTable};

#[derive(Clone, Debug, PartialEq, Default)]
pub struct PriceSettings {
    pub prices: BTreeMap<String, PriceOverride>,
    pub groups: BTreeMap<String, Vec<String>>,
}

impl PriceSettings {
    pub fn count_differences(&self, other: &PriceSettings) -> usize {
        count_differences(&self.prices, &other.prices)
            + count_differences(&self.groups, &other.groups)
    }
}

fn count_differences<T: PartialEq>(
    one: &BTreeMap<String, T>,
    other: &BTreeMap<String, T>,
) -> usize {
    let changed = one
        .iter()
        .filter(|(name, value)| other.get(*name) != Some(*value));
    let missing = other.keys().filter(|name| !one.contains_key(*name));
    changed.count() + missing.count()
}

impl From<BTreeMap<String, PriceOverride>> for PriceSettings {
    fn from(prices: BTreeMap<String, PriceOverride>) -> Self {
        PriceSettings {
            prices,
            ..Default::default()
        }
    }
}

impl PriceTable {
    pub fn set_price_settings(&mut self, settings: PriceSettings) {
        self.overrides = settings.prices;
        self.groups = ModelGroups::build(&settings.groups, &self.free);
    }

    pub fn price_settings(&self) -> PriceSettings {
        PriceSettings {
            prices: self.overrides.clone(),
            groups: self.groups.members.clone(),
        }
    }

    pub fn group_of(&self, model_id: &str) -> Option<&str> {
        self.groups.group_of(model_id)
    }

    pub fn group_names(&self) -> impl Iterator<Item = &str> {
        self.groups.names()
    }

    pub fn group_members(&self, name: &str) -> impl Iterator<Item = &str> {
        self.groups
            .members_of(name)
            .into_iter()
            .flatten()
            .map(String::as_str)
    }

    pub(super) fn group_tier(&self, name: &str) -> Option<u64> {
        self.resolve(name)
            .base()?
            .long_context
            .as_ref()
            .map(|tier| tier.above_prompt_tokens)
    }

    pub fn grouped_members(&self) -> impl Iterator<Item = (&String, &String)> {
        self.groups.owner.iter()
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ModelGroups {
    owner: BTreeMap<String, String>,
    members: BTreeMap<String, Vec<String>>,
}

impl ModelGroups {
    pub(super) fn build(groups: &BTreeMap<String, Vec<String>>, free: &[String]) -> ModelGroups {
        let names: BTreeSet<&str> = groups.keys().map(String::as_str).collect();
        let mut owner: BTreeMap<String, String> = BTreeMap::new();
        let mut members: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (name, raw) in groups {
            if !valid_name(name) {
                continue;
            }
            let mut kept: Vec<String> = Vec::new();
            for member in raw {
                if member.is_empty() || free.contains(member) || names.contains(member.as_str()) {
                    continue;
                }
                if owner.contains_key(member) {
                    continue;
                }
                owner.insert(member.clone(), name.clone());
                kept.push(member.clone());
            }
            if !kept.is_empty() {
                members.insert(name.clone(), kept);
            }
        }
        ModelGroups { owner, members }
    }

    pub fn group_of(&self, model_id: &str) -> Option<&str> {
        self.owner.get(model_id).map(String::as_str)
    }

    pub fn members_of(&self, name: &str) -> Option<&[String]> {
        self.members.get(name).map(Vec::as_slice)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.members.keys().map(String::as_str)
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/')
}

const NAME_SEPARATORS: [char; 6] = ['-', '.', '/', '_', ':', ' '];

fn tail_tokens(id: &str) -> Vec<String> {
    let tail = id.rsplit_once('/').map_or(id, |(_, tail)| tail);
    tail.split(NAME_SEPARATORS)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .collect()
}

fn quantization_start(tokens: &[String]) -> Option<usize> {
    tokens.iter().position(|token| {
        token.starts_with('q')
            && token[1..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
    })
}

pub fn suggest_group_name(members: &[String]) -> String {
    let Some(first) = members.first() else {
        return String::new();
    };
    let tails: Vec<Vec<String>> = members.iter().map(|id| tail_tokens(id)).collect();
    let common: Vec<String> = tails.iter().skip(1).fold(tails[0].clone(), |common, tail| {
        common
            .into_iter()
            .zip(tail.iter().cloned())
            .take_while(|(left, right)| left == right)
            .map(|(left, _)| left)
            .collect()
    });
    let kept = match quantization_start(&common) {
        Some(at) => &common[..at],
        None => &common[..],
    };
    if kept.is_empty() {
        return tail_tokens(first).join("-");
    }
    kept.join("-")
}

#[cfg(test)]
mod tests;
