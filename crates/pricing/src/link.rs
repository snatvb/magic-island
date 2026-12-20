use std::collections::BTreeSet;

use serde::de::Error as _;
use serde::{Deserialize, Serialize, ser::SerializeMap};

use super::{
    ModelPrice, PriceLookup, PriceTable, Resolved, SYNTHETIC, Speed, TokenUsage, cost_of_entry,
};

#[derive(Clone, Debug, PartialEq)]
pub enum PriceOverride {
    Custom {
        price: ModelPrice,
        based_on: Option<String>,
    },
    Linked {
        model: String,
    },
}

impl From<ModelPrice> for PriceOverride {
    fn from(price: ModelPrice) -> Self {
        PriceOverride::Custom {
            price,
            based_on: None,
        }
    }
}

impl PriceOverride {
    pub fn as_custom(&self) -> Option<&ModelPrice> {
        match self {
            PriceOverride::Custom { price, .. } => Some(price),
            PriceOverride::Linked { .. } => None,
        }
    }
}

impl Serialize for PriceOverride {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match self {
            PriceOverride::Linked { model } => {
                let mut map = serializer.serialize_map(Some(1))?;
                map.serialize_entry("same_as", model)?;
                map.end()
            }
            PriceOverride::Custom { price, based_on } => {
                #[derive(Serialize)]
                struct Custom<'a> {
                    #[serde(flatten)]
                    price: &'a ModelPrice,
                    #[serde(skip_serializing_if = "Option::is_none")]
                    based_on: &'a Option<String>,
                }
                Custom { price, based_on }.serialize(serializer)
            }
        }
    }
}

#[derive(Deserialize)]
struct Stored {
    #[serde(default)]
    same_as: Option<String>,
    #[serde(flatten)]
    price: ModelPrice,
    #[serde(default)]
    based_on: Option<String>,
}

impl<'de> Deserialize<'de> for PriceOverride {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let stored = Stored::deserialize(deserializer)?;
        match stored.same_as {
            Some(model) if model.is_empty() => Err(D::Error::custom("same_as must name a model")),
            Some(model) => Ok(PriceOverride::Linked { model }),
            None => match stored.based_on {
                Some(model) if model.is_empty() => {
                    Err(D::Error::custom("based_on must name a model"))
                }
                based_on => Ok(PriceOverride::Custom {
                    price: stored.price,
                    based_on,
                }),
            },
        }
    }
}

enum LinkStep<'a> {
    Settled(Resolved<'a>),
    Follow(&'a str),
}

fn routes_to(key: &str, model_id: &str) -> bool {
    key.strip_suffix(model_id)
        .is_some_and(|provider| provider.ends_with('/'))
}

#[derive(Clone, Copy)]
pub(super) struct Resolution<'a> {
    pub(super) resolved: Resolved<'a>,
    pub(super) linked: bool,
}

impl Resolution<'_> {
    pub(super) fn chosen_by_user(&self) -> bool {
        self.linked || matches!(self.resolved, Resolved::Override { .. })
    }

    pub(super) fn cost(&self, usage: &TokenUsage, speed: Speed, long_context: bool) -> Option<f64> {
        match self.resolved {
            Resolved::Override { price } => Some(price.tier_ref(long_context).subtotal(usage)),
            Resolved::Table { entry, .. } => Some(cost_of_entry(entry, usage, speed, long_context)),
            Resolved::Free => Some(0.0),
            Resolved::Miss => None,
        }
    }

    pub(super) fn long_context(&self, usage: &TokenUsage) -> bool {
        match self.resolved {
            Resolved::Override { price } => price.tier_applies(usage),
            Resolved::Table { entry, .. } => entry.base.tier_applies(usage),
            Resolved::Free | Resolved::Miss => false,
        }
    }

    pub(super) fn cost_for(&self, usage: &TokenUsage, speed: Speed) -> Option<f64> {
        self.cost(usage, speed, self.long_context(usage))
    }

    pub(super) fn base(&self) -> Option<&ModelPrice> {
        match self.resolved {
            Resolved::Override { price } => Some(price),
            Resolved::Table { entry, .. } => Some(&entry.base),
            Resolved::Free | Resolved::Miss => None,
        }
    }
}

impl PriceTable {
    pub fn priced_by_user(&self, model_id: &str) -> bool {
        self.resolve(model_id).chosen_by_user()
    }

    pub fn builtin_models(&self) -> Vec<String> {
        self.models.keys().cloned().collect()
    }

    pub fn offered_models(
        &self,
        seen: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> BTreeSet<String> {
        let mut offered: BTreeSet<String> = self.models.keys().cloned().collect();
        offered.extend(self.groups.names().map(str::to_string));
        let seen: Vec<String> = seen.into_iter().map(|id| id.as_ref().to_string()).collect();
        for id in seen.iter().chain(self.overrides.keys()) {
            let id = id.as_str();
            if id == SYNTHETIC {
                continue;
            }
            if matches!(
                self.lookup(id, &TokenUsage::default()),
                PriceLookup::Priced { .. }
            ) {
                offered.insert(id.to_string());
            }
        }
        offered
    }

    pub fn base_price(&self, model_id: &str) -> Option<ModelPrice> {
        self.resolve(model_id).base().cloned()
    }

    pub(super) fn resolve(&self, model_id: &str) -> Resolution<'_> {
        let mut node = model_id;
        let mut linked = false;
        for _ in 0..=self.link_steps_before_cycle() {
            match self.link_step(node) {
                LinkStep::Settled(resolved) => return Resolution { resolved, linked },
                LinkStep::Follow(next) => {
                    linked = true;
                    node = next;
                }
            }
        }
        Resolution {
            resolved: Resolved::Miss,
            linked: true,
        }
    }

    fn link_steps_before_cycle(&self) -> usize {
        self.overrides.len() + self.groups.names().count()
    }

    fn link_step(&self, model_id: &str) -> LinkStep<'_> {
        match self.user_entry(model_id) {
            Some(PriceOverride::Custom { price, .. }) => {
                LinkStep::Settled(Resolved::Override { price })
            }
            Some(PriceOverride::Linked { model }) => LinkStep::Follow(model.as_str()),
            None => match self.groups.group_of(model_id) {
                Some(name) => LinkStep::Follow(name),
                None => LinkStep::Settled(self.resolve_table(model_id)),
            },
        }
    }

    fn user_entry(&self, model_id: &str) -> Option<&PriceOverride> {
        if let Some(entry) = self.overrides.get(model_id) {
            return Some(entry);
        }
        if self.groups.group_of(model_id).is_some() {
            return None;
        }
        if !matches!(self.resolve_table(model_id), Resolved::Miss) {
            return None;
        }
        self.routed_entry(model_id)
    }

    fn routed_entry(&self, model_id: &str) -> Option<&PriceOverride> {
        let mut routed = self
            .overrides
            .iter()
            .filter(|(key, _)| routes_to(key, model_id));
        match (routed.next(), routed.next()) {
            (Some((_, entry)), None) => Some(entry),
            _ => None,
        }
    }

    pub(super) fn override_tier(&self, model_id: &str) -> Option<u64> {
        let resolution = self.resolve(model_id);
        resolution
            .base()?
            .long_context
            .as_ref()
            .map(|tier| tier.above_prompt_tokens)
    }
}
