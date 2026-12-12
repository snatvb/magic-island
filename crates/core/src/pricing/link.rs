use serde::de::Error as _;
use serde::{Deserialize, Serialize, ser::SerializeMap};

use super::{Linked, ModelPrice, PriceTable, Resolved};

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

impl PriceTable {
    pub fn builtin_models(&self) -> Vec<String> {
        self.models.keys().cloned().collect()
    }

    pub fn base_price(&self, model_id: &str) -> Option<ModelPrice> {
        match self.resolve(model_id) {
            Resolved::Override { price } => Some(price.clone()),
            Resolved::Linked {
                target: Linked::Custom { price },
            } => Some(price.clone()),
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => Some(entry.base.clone()),
            Resolved::Linked {
                target: Linked::Free,
            } => None,
            Resolved::Table { entry, .. } => Some(entry.base.clone()),
            Resolved::Free | Resolved::Miss => None,
        }
    }

    pub(super) fn resolve<'a>(&'a self, model_id: &'a str) -> Resolved<'a> {
        let mut chain = vec![model_id];
        self.resolve_target(model_id, &mut chain)
    }

    fn resolve_target<'a>(&'a self, model_id: &'a str, chain: &mut Vec<&'a str>) -> Resolved<'a> {
        match self.user_entry(model_id) {
            Some(PriceOverride::Custom { price, .. }) => Resolved::Override { price },
            Some(PriceOverride::Linked { model }) => {
                if chain.contains(&model.as_str()) {
                    return Resolved::Miss;
                }
                chain.push(model);
                match self.resolve_target(model, chain) {
                    Resolved::Override { price } => Resolved::Linked {
                        target: Linked::Custom { price },
                    },
                    Resolved::Table { entry, .. } => Resolved::Linked {
                        target: Linked::Builtin { entry },
                    },
                    Resolved::Free => Resolved::Linked {
                        target: Linked::Free,
                    },
                    linked @ Resolved::Linked { .. } => linked,
                    Resolved::Miss => Resolved::Miss,
                }
            }
            None => self.resolve_table(model_id),
        }
    }

    fn user_entry(&self, model_id: &str) -> Option<&PriceOverride> {
        if let Some(entry) = self.overrides.get(model_id) {
            return Some(entry);
        }
        if !matches!(self.resolve_table(model_id), Resolved::Miss) {
            return None;
        }
        let suffix = format!("/{model_id}");
        let mut routed = self
            .overrides
            .iter()
            .filter(|(key, _)| key.ends_with(&suffix));
        match (routed.next(), routed.next()) {
            (Some((_, entry)), None) => Some(entry),
            _ => None,
        }
    }

    pub(super) fn override_tier(&self, model_id: &str) -> Option<u64> {
        match self.resolve(model_id) {
            Resolved::Override { price } => price
                .long_context
                .as_ref()
                .map(|tier| tier.above_prompt_tokens),
            Resolved::Linked {
                target: Linked::Custom { price },
            } => price
                .long_context
                .as_ref()
                .map(|tier| tier.above_prompt_tokens),
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => entry
                .base
                .long_context
                .as_ref()
                .map(|tier| tier.above_prompt_tokens),
            _ => None,
        }
    }
}
