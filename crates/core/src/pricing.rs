use std::collections::BTreeMap;

use serde::Deserialize;

mod embedded;
mod family;
mod link;

pub use link::PriceOverride;

const PER_MILLION: f64 = 1_000_000.0;

#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ModelPrice {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub long_context: Option<Box<Tier>>,
}

#[derive(Clone, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Tier {
    pub above_prompt_tokens: u64,
    #[serde(flatten)]
    pub price: ModelPrice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TokenUsage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
}

impl TokenUsage {
    pub fn prompt_tokens(&self) -> u64 {
        self.input + self.cache_read + self.cache_write_5m + self.cache_write_1h
    }

    pub fn work_tokens(&self) -> u64 {
        self.input + self.output + self.cache_write_5m + self.cache_write_1h
    }

    pub fn processed_tokens(&self) -> u64 {
        self.prompt_tokens() + self.output
    }

    pub fn max_each(self, other: TokenUsage) -> TokenUsage {
        TokenUsage {
            input: self.input.max(other.input),
            output: self.output.max(other.output),
            cache_read: self.cache_read.max(other.cache_read),
            cache_write_5m: self.cache_write_5m.max(other.cache_write_5m),
            cache_write_1h: self.cache_write_1h.max(other.cache_write_1h),
        }
    }
}

impl ModelPrice {
    fn subtotal(&self, usage: &TokenUsage) -> f64 {
        (self.input * usage.input as f64
            + self.output * usage.output as f64
            + self.cache_read * usage.cache_read as f64
            + self.cache_write_5m * usage.cache_write_5m as f64
            + self.cache_write_1h * usage.cache_write_1h as f64)
            / PER_MILLION
    }

    pub fn tier_applies(&self, usage: &TokenUsage) -> bool {
        self.long_context
            .as_ref()
            .is_some_and(|tier| usage.prompt_tokens() > tier.above_prompt_tokens)
    }

    pub fn tier_price(&self, long_context: bool) -> ModelPrice {
        match &self.long_context {
            Some(tier) if long_context => ModelPrice {
                long_context: None,
                ..tier.price.clone()
            },
            _ => ModelPrice {
                long_context: None,
                ..self.clone()
            },
        }
    }

    pub fn price_for(&self, usage: &TokenUsage) -> ModelPrice {
        self.tier_price(self.tier_applies(usage))
    }
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Speed {
    #[default]
    Standard,
    Fast,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceSource {
    Override,
    Exact,
    Family,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriceInputError {
    Negative,
    NotANumber,
    TooLarge,
}

pub const MAX_PRICE: f64 = 10_000.0;

pub const DEFAULT_TIER_THRESHOLD: u64 = 200_000;

pub fn parse_threshold(text: &str) -> Result<u64, PriceInputError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_TIER_THRESHOLD);
    }
    let digits = trimmed.replace(',', "");
    let value = digits
        .parse::<u64>()
        .map_err(|_| PriceInputError::NotANumber)?;
    if value > i64::MAX as u64 {
        return Err(PriceInputError::TooLarge);
    }
    Ok(value)
}

pub fn parse_price_input(text: &str) -> Result<f64, PriceInputError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(0.0);
    }
    let body = trimmed.strip_prefix('$').unwrap_or(trimmed);
    if body.matches(['.', ',']).count() > 1 {
        return Err(PriceInputError::NotANumber);
    }
    let value = body
        .replace(',', ".")
        .parse::<f64>()
        .map_err(|_| PriceInputError::NotANumber)?;
    if !value.is_finite() {
        return Err(PriceInputError::NotANumber);
    }
    if value < 0.0 {
        return Err(PriceInputError::Negative);
    }
    if value > MAX_PRICE {
        return Err(PriceInputError::TooLarge);
    }
    Ok(value + 0.0)
}

pub fn format_price(value: f64) -> String {
    let text = format!("{value:.4}");
    let without_zeros = text.trim_end_matches('0');
    without_zeros
        .strip_suffix('.')
        .unwrap_or(without_zeros)
        .to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub enum PriceLookup {
    Priced {
        price: ModelPrice,
        source: PriceSource,
    },
    Free,
    Unknown,
}

#[derive(Clone, Deserialize)]
struct Entry {
    #[serde(flatten)]
    base: ModelPrice,
    #[serde(default = "multiplier_one")]
    fast_multiplier: f64,
}

#[derive(Deserialize)]
struct PriceFile {
    models: BTreeMap<String, Entry>,
    families: BTreeMap<String, String>,
    #[serde(default)]
    free: Vec<String>,
}

fn multiplier_one() -> f64 {
    1.0
}

#[derive(Clone)]
pub struct PriceTable {
    models: BTreeMap<String, Entry>,
    families: BTreeMap<String, String>,
    free: Vec<String>,
    overrides: BTreeMap<String, PriceOverride>,
}

enum Resolved<'a> {
    Override {
        price: &'a ModelPrice,
    },
    Linked {
        target: Linked<'a>,
    },
    Free,
    Table {
        entry: &'a Entry,
        source: PriceSource,
    },
    Miss,
}

enum Linked<'a> {
    Custom { price: &'a ModelPrice },
    Builtin { entry: &'a Entry },
    Free,
}

impl PriceTable {
    pub fn from_json(json: &str) -> Result<PriceTable, serde_json::Error> {
        let file: PriceFile = serde_json::from_str(json)?;
        Ok(PriceTable {
            models: file.models,
            families: file.families,
            free: file.free,
            overrides: BTreeMap::new(),
        })
    }

    pub fn set_overrides(&mut self, overrides: BTreeMap<String, PriceOverride>) {
        self.overrides = overrides;
    }

    pub fn builtin_lookup(&self, model_id: &str) -> PriceLookup {
        match self.resolve_table(model_id) {
            Resolved::Free => PriceLookup::Free,
            Resolved::Table { entry, source } => PriceLookup::Priced {
                price: entry.base.price_for(&TokenUsage::default()),
                source,
            },
            _ => PriceLookup::Unknown,
        }
    }

    pub fn lookup(&self, model_id: &str, usage: &TokenUsage) -> PriceLookup {
        match self.resolve(model_id) {
            Resolved::Override { price } => PriceLookup::Priced {
                price: price.price_for(usage),
                source: PriceSource::Override,
            },
            Resolved::Linked {
                target: Linked::Custom { price },
            } => PriceLookup::Priced {
                price: price.price_for(usage),
                source: PriceSource::Override,
            },
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => PriceLookup::Priced {
                price: entry.base.price_for(usage),
                source: PriceSource::Override,
            },
            Resolved::Linked {
                target: Linked::Free,
            } => PriceLookup::Free,
            Resolved::Free => PriceLookup::Free,
            Resolved::Table { entry, source } => PriceLookup::Priced {
                price: entry.base.price_for(usage),
                source,
            },
            Resolved::Miss => PriceLookup::Unknown,
        }
    }

    pub fn cost_usd(&self, model_id: &str, usage: &TokenUsage, speed: Speed) -> Option<f64> {
        match self.resolve(model_id) {
            Resolved::Override { price } => Some(price.price_for(usage).subtotal(usage)),
            Resolved::Linked {
                target: Linked::Custom { price },
            } => Some(price.price_for(usage).subtotal(usage)),
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => Some(cost_of_entry(
                entry,
                usage,
                speed,
                self.long_context(model_id, usage),
            )),
            Resolved::Linked {
                target: Linked::Free,
            } => Some(0.0),
            _ => self.cost_of_tokens(model_id, usage, speed, self.long_context(model_id, usage)),
        }
    }

    pub fn cost_of_tokens(
        &self,
        model_id: &str,
        usage: &TokenUsage,
        speed: Speed,
        long_context: bool,
    ) -> Option<f64> {
        match self.resolve_table(model_id) {
            Resolved::Free => Some(0.0),
            Resolved::Table { entry, .. } => Some(cost_of_entry(entry, usage, speed, long_context)),
            _ => None,
        }
    }

    pub fn cost_of_row(
        &self,
        model_id: &str,
        tokens: &TokenUsage,
        unreported: &TokenUsage,
        speed: Speed,
        long_context: bool,
        reported_usd: f64,
    ) -> f64 {
        match self.resolve(model_id) {
            Resolved::Override { price } => price.tier_price(long_context).subtotal(tokens),
            Resolved::Linked {
                target: Linked::Custom { price },
            } => price.tier_price(long_context).subtotal(tokens),
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => cost_of_entry(entry, tokens, speed, long_context),
            Resolved::Linked {
                target: Linked::Free,
            } => 0.0,
            _ => {
                reported_usd
                    + self
                        .cost_of_tokens(model_id, unreported, speed, long_context)
                        .unwrap_or_default()
            }
        }
    }

    pub fn tiers(&self) -> BTreeMap<String, u64> {
        let mut tiers: BTreeMap<String, u64> = self
            .models
            .iter()
            .filter_map(|(model, entry)| {
                entry
                    .base
                    .long_context
                    .as_ref()
                    .map(|tier| (model.clone(), tier.above_prompt_tokens))
            })
            .collect();
        for key in self.overrides.keys() {
            if let Some(threshold) = self.override_tier(key) {
                tiers.insert(key.clone(), threshold);
            }
        }
        tiers
    }

    pub fn long_context(&self, model_id: &str, usage: &TokenUsage) -> bool {
        match self.resolve(model_id) {
            Resolved::Override { price } => price.tier_applies(usage),
            Resolved::Linked {
                target: Linked::Custom { price },
            } => price.tier_applies(usage),
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => entry.base.tier_applies(usage),
            Resolved::Linked {
                target: Linked::Free,
            } => false,
            Resolved::Free => false,
            Resolved::Table { entry, .. } => entry.base.tier_applies(usage),
            Resolved::Miss => false,
        }
    }

    pub fn builtin_tier(&self, model_id: &str) -> Option<Tier> {
        match self.resolve_table(model_id) {
            Resolved::Table { entry, .. } => entry.base.long_context.as_deref().cloned(),
            _ => None,
        }
    }

    pub fn cost_with_report(
        &self,
        model_id: &str,
        usage: &TokenUsage,
        speed: Speed,
        reported: Option<f64>,
    ) -> Option<f64> {
        match self.resolve(model_id) {
            Resolved::Override { price } => Some(price.price_for(usage).subtotal(usage)),
            Resolved::Linked {
                target: Linked::Custom { price },
            } => Some(price.price_for(usage).subtotal(usage)),
            Resolved::Linked {
                target: Linked::Builtin { entry },
            } => Some(cost_of_entry(
                entry,
                usage,
                speed,
                self.long_context(model_id, usage),
            )),
            Resolved::Linked {
                target: Linked::Free,
            } => Some(0.0),
            _ => match reported {
                Some(reported) if reported > 0.0 => Some(reported),
                _ => self.cost_usd(model_id, usage, speed),
            },
        }
    }

    fn resolve_table(&self, model_id: &str) -> Resolved<'_> {
        if self.free.iter().any(|free| free == model_id) {
            return Resolved::Free;
        }
        if let Some(entry) = self.models.get(model_id) {
            return Resolved::Table {
                entry,
                source: PriceSource::Exact,
            };
        }
        match self.family_match(model_id) {
            Some((_family, entry)) => Resolved::Table {
                entry,
                source: PriceSource::Family,
            },
            None => Resolved::Miss,
        }
    }
}

fn cost_of_entry(entry: &Entry, usage: &TokenUsage, speed: Speed, long_context: bool) -> f64 {
    let fast = if speed == Speed::Fast {
        entry.fast_multiplier
    } else {
        1.0
    };
    entry.base.tier_price(long_context).subtotal(usage) * fast
}

#[cfg(test)]
mod link_grid_tests;
#[cfg(test)]
mod link_grid_toml;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod override_tests;
#[cfg(test)]
mod tests;
