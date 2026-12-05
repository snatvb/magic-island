use std::collections::BTreeMap;

use serde::Deserialize;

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
    overrides: BTreeMap<String, ModelPrice>,
}

enum Resolved<'a> {
    Override {
        price: &'a ModelPrice,
    },
    Free,
    Table {
        entry: &'a Entry,
        source: PriceSource,
    },
    Miss,
}

impl PriceTable {
    pub fn embedded() -> PriceTable {
        Self::from_json(include_str!("../prices/claude.json"))
            .expect("prices/claude.json must be valid")
    }

    pub fn from_json(json: &str) -> Result<PriceTable, serde_json::Error> {
        let file: PriceFile = serde_json::from_str(json)?;
        Ok(PriceTable {
            models: file.models,
            families: file.families,
            free: file.free,
            overrides: BTreeMap::new(),
        })
    }

    pub fn set_overrides(&mut self, overrides: BTreeMap<String, ModelPrice>) {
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
            Resolved::Table { entry, .. } => {
                let fast = if speed == Speed::Fast {
                    entry.fast_multiplier
                } else {
                    1.0
                };
                Some(entry.base.tier_price(long_context).subtotal(usage) * fast)
            }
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
        match self.override_for(model_id) {
            Some(price) => price.tier_price(long_context).subtotal(tokens),
            None => {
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
        for (key, price) in &self.overrides {
            if let Some(tier) = price.long_context.as_ref() {
                tiers.insert(key.clone(), tier.above_prompt_tokens);
            }
        }
        tiers
    }

    pub fn long_context(&self, model_id: &str, usage: &TokenUsage) -> bool {
        if let Some(price) = self.override_for(model_id) {
            return price.tier_applies(usage);
        }
        match self.resolve_table(model_id) {
            Resolved::Table { entry, .. } => entry.base.tier_applies(usage),
            _ => false,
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
        if let Some(price) = self.override_for(model_id) {
            return Some(price.price_for(usage).subtotal(usage));
        }
        match reported {
            Some(reported) if reported > 0.0 => Some(reported),
            _ => self.cost_usd(model_id, usage, speed),
        }
    }

    pub fn family_of(&self, model_id: &str) -> Option<&str> {
        self.family_match(model_id).map(|(family, _entry)| family)
    }

    fn family_match(&self, model_id: &str) -> Option<(&str, &Entry)> {
        let lowered = model_id.to_lowercase();
        self.families
            .iter()
            .filter(|(family, _target)| lowered.contains(family.as_str()))
            .find_map(|(family, target)| {
                self.models
                    .get(target)
                    .map(|entry| (family.as_str(), entry))
            })
    }

    fn override_for(&self, model_id: &str) -> Option<&ModelPrice> {
        if let Some(price) = self.overrides.get(model_id) {
            return Some(price);
        }
        if !matches!(self.resolve_table(model_id), Resolved::Miss) {
            return None;
        }
        let suffix = format!("/{model_id}");
        let mut routed = self
            .overrides
            .iter()
            .filter(|(key, _price)| key.ends_with(&suffix));
        match (routed.next(), routed.next()) {
            (Some((_key, price)), None) => Some(price),
            _ => None,
        }
    }

    fn resolve(&self, model_id: &str) -> Resolved<'_> {
        match self.override_for(model_id) {
            Some(price) => Resolved::Override { price },
            None => self.resolve_table(model_id),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(
        input: u64,
        output: u64,
        cache_read: u64,
        cache_write_5m: u64,
        cache_write_1h: u64,
    ) -> TokenUsage {
        TokenUsage {
            input,
            output,
            cache_read,
            cache_write_5m,
            cache_write_1h,
        }
    }

    fn priced(lookup: PriceLookup) -> (ModelPrice, PriceSource) {
        match lookup {
            PriceLookup::Priced { price, source } => (price, source),
            other => panic!("expected a priced lookup, got {other:?}"),
        }
    }

    fn flat(id: &str, input: f64) -> BTreeMap<String, ModelPrice> {
        BTreeMap::from([(
            id.to_string(),
            ModelPrice {
                input,
                ..ModelPrice::default()
            },
        )])
    }

    fn tiered(id: &str, input: f64, above: u64, tier_input: f64) -> BTreeMap<String, ModelPrice> {
        BTreeMap::from([(
            id.to_string(),
            ModelPrice {
                input,
                long_context: Some(Box::new(Tier {
                    above_prompt_tokens: above,
                    price: ModelPrice {
                        input: tier_input,
                        ..ModelPrice::default()
                    },
                })),
                ..ModelPrice::default()
            },
        )])
    }

    fn within(cost: Option<f64>, expected: f64) -> bool {
        cost.is_some_and(|cost| (cost - expected).abs() < 1e-9)
    }

    #[test]
    fn opus_input_one_million_standard() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-opus-5-5",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
        );
        assert_eq!(cost, Some(4.0));
    }

    #[test]
    fn opus_output_one_million_fast_doubles() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-opus-5-5",
            &usage(0, 1_000_000, 0, 0, 0),
            Speed::Fast,
        );
        assert_eq!(cost, Some(40.0));
    }

    #[test]
    fn opus_all_fields_sum_to_base_rates() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-opus-5-5",
            &usage(1_000_000, 1_000_000, 1_000_000, 1_000_000, 1_000_000),
            Speed::Standard,
        );
        assert!(within(cost, 37.2), "{cost:?}");
    }

    #[test]
    fn haiku_at_threshold_uses_base_price() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-haiku-5-5",
            &usage(100_000, 0, 0, 0, 0),
            Speed::Standard,
        );
        assert!(within(cost, 0.01), "{cost:?}");
    }

    #[test]
    fn work_tokens_count_input_output_and_cache_writes_but_not_cache_reads() {
        assert_eq!(
            usage(1_000, 500, 9_000, 100, 50).work_tokens(),
            1_000 + 500 + 100 + 50
        );
        assert_eq!(usage(0, 0, 0, 0, 0).work_tokens(), 0);
        assert_eq!(usage(0, 0, 7_777, 0, 0).work_tokens(), 0);
    }

    #[test]
    fn haiku_above_threshold_uses_tier_price() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-haiku-5-5",
            &usage(100_001, 0, 0, 0, 0),
            Speed::Standard,
        );
        assert!(within(cost, 100_001.0 * 0.50 / 1_000_000.0), "{cost:?}");
    }

    #[test]
    fn haiku_tier_triggers_on_prompt_tokens_across_fields() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-haiku-5-5",
            &usage(60_000, 0, 60_000, 0, 0),
            Speed::Standard,
        );
        assert!(within(cost, 0.033), "{cost:?}");
    }

    #[test]
    fn haiku_cache_writes_count_toward_the_tier() {
        let table = PriceTable::embedded();
        let cost = table.cost_usd(
            "claude-haiku-5-5",
            &usage(50_000, 0, 0, 30_000, 30_000),
            Speed::Standard,
        );
        assert!(
            within(
                cost,
                (50_000.0 * 0.50 + 30_000.0 * 0.625 + 30_000.0 * 1.0) / 1_000_000.0
            ),
            "{cost:?}"
        );
    }

    #[test]
    fn family_of_agrees_with_lookup_and_short_model() {
        let table = PriceTable::embedded();
        assert_eq!(table.family_of("claude-opus-haiku-x"), Some("haiku"));
        assert_eq!(
            crate::model_name::short_model(&table, "claude-opus-haiku-x"),
            "haiku"
        );
        let (price, source) = priced(table.lookup("claude-opus-haiku-x", &usage(0, 0, 0, 0, 0)));
        assert_eq!(source, PriceSource::Family);
        assert_eq!(price.input, 0.10);
    }

    #[test]
    fn unknown_suffix_resolves_to_family() {
        let table = PriceTable::embedded();
        let (price, source) = priced(table.lookup("claude-opus-5-5[1m]", &usage(0, 0, 0, 0, 0)));
        assert_eq!(source, PriceSource::Family);
        assert_eq!(price.input, 4.0);
    }

    #[test]
    fn family_match_is_case_insensitive() {
        let table = PriceTable::embedded();
        let (price, source) = priced(table.lookup("CLAUDE-SONNET-9", &usage(0, 0, 0, 0, 0)));
        assert_eq!(source, PriceSource::Family);
        assert_eq!(price.input, 2.0);
        assert_eq!(price.output, 10.0);
    }

    #[test]
    fn synthetic_is_free() {
        let table = PriceTable::embedded();
        assert_eq!(
            table.lookup("<synthetic>", &TokenUsage::default()),
            PriceLookup::Free
        );
        assert_eq!(
            table.cost_usd("<synthetic>", &TokenUsage::default(), Speed::Standard),
            Some(0.0)
        );
    }

    #[test]
    fn unlisted_model_is_unknown() {
        let table = PriceTable::embedded();
        assert_eq!(
            table.lookup("qwen3.8-flash-next", &TokenUsage::default()),
            PriceLookup::Unknown
        );
        assert_eq!(
            table.cost_usd(
                "qwen3.8-flash-next",
                &TokenUsage::default(),
                Speed::Standard
            ),
            None
        );
    }

    #[test]
    fn override_priced_unlisted_model() {
        let mut table = PriceTable::embedded();
        table.set_overrides(flat("qwen3.8-flash-next", 1.0));
        let (price, source) =
            priced(table.lookup("qwen3.8-flash-next", &usage(1_000_000, 0, 0, 0, 0)));
        assert_eq!(source, PriceSource::Override);
        assert_eq!(price.input, 1.0);
        assert_eq!(
            table.cost_usd(
                "qwen3.8-flash-next",
                &usage(1_000_000, 0, 0, 0, 0),
                Speed::Standard
            ),
            Some(1.0)
        );
    }

    fn routed(keys: &[(&str, f64)]) -> PriceTable {
        let mut table = PriceTable::embedded();
        table.set_overrides(
            keys.iter()
                .flat_map(|(key, input)| flat(key, *input))
                .collect(),
        );
        table
    }

    fn million_input_cost(table: &PriceTable, model: &str) -> Option<f64> {
        table.cost_usd(model, &usage(1_000_000, 0, 0, 0, 0), Speed::Standard)
    }

    #[test]
    fn an_override_routed_through_a_provider_prices_the_bare_model_id() {
        let table = routed(&[("gateway/qwen3.8-flash-next", 0.5)]);
        let (price, source) = priced(table.lookup("qwen3.8-flash-next", &TokenUsage::default()));
        assert_eq!(source, PriceSource::Override);
        assert_eq!(price.input, 0.5);
        assert_eq!(million_input_cost(&table, "qwen3.8-flash-next"), Some(0.5));
        assert_eq!(
            table.cost_with_report(
                "qwen3.8-flash-next",
                &usage(1_000_000, 0, 0, 0, 0),
                Speed::Standard,
                Some(9.0)
            ),
            Some(0.5)
        );
        assert_eq!(
            table.cost_of_row(
                "qwen3.8-flash-next",
                &usage(1_000_000, 0, 0, 0, 0),
                &TokenUsage::default(),
                Speed::Standard,
                false,
                0.0
            ),
            0.5
        );
        assert_eq!(million_input_cost(&table, "flash-next"), None);
    }

    #[test]
    fn a_routed_override_never_reprices_a_model_the_builtin_table_knows() {
        let table = routed(&[
            ("gateway/claude-opus-5-5", 0.1),
            ("gateway/claude-haiku-5-5", 0.1),
        ]);
        assert_eq!(million_input_cost(&table, "claude-opus-5-5"), Some(4.0));
        assert_eq!(
            table.cost_usd(
                "claude-opus-5-5",
                &usage(1_000_000, 0, 0, 0, 0),
                Speed::Fast
            ),
            Some(8.0)
        );
        let (_price, source) = priced(table.lookup("claude-opus-5-5", &TokenUsage::default()));
        assert_eq!(source, PriceSource::Exact);
        assert!(within(
            table.cost_usd(
                "claude-haiku-5-5",
                &usage(150_000, 0, 0, 0, 0),
                Speed::Standard
            ),
            0.075
        ));
        assert_eq!(
            million_input_cost(&table, "gateway/claude-opus-5-5"),
            Some(0.1)
        );
    }

    #[test]
    fn two_providers_routing_the_same_model_leave_it_unpriced() {
        let table = routed(&[
            ("gateway/qwen3.8-flash-next", 0.5),
            ("other/qwen3.8-flash-next", 0.7),
        ]);
        assert_eq!(
            table.lookup("qwen3.8-flash-next", &TokenUsage::default()),
            PriceLookup::Unknown
        );
        assert_eq!(million_input_cost(&table, "qwen3.8-flash-next"), None);
    }

    #[test]
    fn an_exact_override_wins_over_a_routed_one() {
        let table = routed(&[
            ("qwen3.8-flash-next", 2.0),
            ("gateway/qwen3.8-flash-next", 0.5),
            ("other/qwen3.8-flash-next", 0.7),
        ]);
        assert_eq!(million_input_cost(&table, "qwen3.8-flash-next"), Some(2.0));
        assert_eq!(
            million_input_cost(&table, "gateway/qwen3.8-flash-next"),
            Some(0.5)
        );
    }

    #[test]
    fn override_beats_table_and_fast_multiplier() {
        let mut table = PriceTable::embedded();
        table.set_overrides(flat("claude-opus-5-5", 1.0));
        let cost = table.cost_usd(
            "claude-opus-5-5",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Fast,
        );
        assert_eq!(cost, Some(1.0));
    }

    #[test]
    fn empty_overrides_clear_previous_ones() {
        let mut table = PriceTable::embedded();
        table.set_overrides(flat("claude-opus-5-5", 1.0));
        table.set_overrides(BTreeMap::new());
        let (_, source) = priced(table.lookup("claude-opus-5-5", &TokenUsage::default()));
        assert_eq!(source, PriceSource::Exact);
    }

    #[test]
    fn malformed_json_is_rejected() {
        assert!(PriceTable::from_json("{").is_err());
    }

    #[test]
    fn embedded_table_has_fable_exact() {
        let table = PriceTable::embedded();
        let (_, source) = priced(table.lookup("claude-fable-5-2", &TokenUsage::default()));
        assert_eq!(source, PriceSource::Exact);
    }

    #[test]
    fn max_each_takes_field_wise_maximum() {
        let left = usage(1, 5, 0, 0, 0);
        let right = usage(3, 2, 0, 0, 0);
        assert_eq!(left.max_each(right), usage(3, 5, 0, 0, 0));
    }

    #[test]
    fn price_input_parses_the_documented_forms() {
        for (text, expected) in [
            ("", 0.0),
            ("   ", 0.0),
            ("3", 3.0),
            (" 3 ", 3.0),
            ("$3", 3.0),
            ("1.25", 1.25),
            ("1,25", 1.25),
            ("0", 0.0),
            ("-0", 0.0),
        ] {
            assert_eq!(parse_price_input(text), Ok(expected), "{text:?}");
        }
    }

    #[test]
    fn price_input_rejects_negative_values() {
        assert_eq!(parse_price_input("-1"), Err(PriceInputError::Negative));
        assert_eq!(parse_price_input("-0.5"), Err(PriceInputError::Negative));
    }

    #[test]
    fn price_input_rejects_everything_that_is_not_a_finite_number() {
        for text in ["abc", "1,2,3", "1.2,3", "1e999", "inf", "NaN", "$"] {
            assert_eq!(
                parse_price_input(text),
                Err(PriceInputError::NotANumber),
                "{text:?}"
            );
        }
    }

    #[test]
    fn price_input_accepts_the_bound_and_rejects_beyond_it() {
        assert_eq!(parse_price_input("10000"), Ok(10000.0));
        assert_eq!(parse_price_input("$10000"), Ok(10000.0));
        assert_eq!(
            parse_price_input("10000.01"),
            Err(PriceInputError::TooLarge)
        );
        assert_eq!(parse_price_input("1e300"), Err(PriceInputError::TooLarge));
    }

    #[test]
    fn a_negative_zero_price_is_stored_as_positive_zero() {
        let parsed = parse_price_input("-0").expect("zero is a valid price");
        assert_eq!(parsed, 0.0);
        assert!(parsed.is_sign_positive());
    }

    #[test]
    fn format_price_keeps_at_most_four_decimals_without_trailing_zeros() {
        assert_eq!(format_price(5.0), "5");
        assert_eq!(format_price(0.5), "0.5");
        assert_eq!(format_price(6.25), "6.25");
        assert_eq!(format_price(0.30000001), "0.3");
        assert_eq!(format_price(0.0), "0");
        assert_eq!(format_price(1.23456), "1.2346");
    }

    #[test]
    fn builtin_lookup_ignores_the_override_on_an_exact_model() {
        let mut table = PriceTable::embedded();
        table.set_overrides(flat("claude-opus-5", 9.0));
        let (price, source) = priced(table.builtin_lookup("claude-opus-5"));
        assert_eq!(source, PriceSource::Exact);
        assert_eq!(price.input, 5.0);
        let (override_price, override_source) =
            priced(table.lookup("claude-opus-5", &TokenUsage::default()));
        assert_eq!(override_source, PriceSource::Override);
        assert_eq!(override_price.input, 9.0);
    }

    #[test]
    fn builtin_lookup_reports_a_family_match() {
        let table = PriceTable::embedded();
        let (price, source) = priced(table.builtin_lookup("claude-opus-9-test"));
        assert_eq!(source, PriceSource::Family);
        assert_eq!(price.input, 4.0);
    }

    #[test]
    fn builtin_lookup_reports_free_and_unknown() {
        let table = PriceTable::embedded();
        assert_eq!(table.builtin_lookup("<synthetic>"), PriceLookup::Free);
        assert_eq!(
            table.builtin_lookup("qwen3.8-flash-next"),
            PriceLookup::Unknown
        );
    }

    #[test]
    fn cost_with_report_uses_the_reported_price_when_unpriced() {
        let table = PriceTable::embedded();
        let cost = table.cost_with_report(
            "qwen3.8-flash-next",
            &usage(1_000, 500, 0, 0, 0),
            Speed::Standard,
            Some(0.5),
        );
        assert_eq!(cost, Some(0.5));
    }

    #[test]
    fn cost_with_report_ignores_zero_and_missing_reported() {
        let table = PriceTable::embedded();
        assert_eq!(
            table.cost_with_report(
                "claude-opus-5-5",
                &usage(1_000_000, 0, 0, 0, 0),
                Speed::Standard,
                None
            ),
            Some(4.0)
        );
        assert_eq!(
            table.cost_with_report(
                "claude-opus-5-5",
                &usage(1_000_000, 0, 0, 0, 0),
                Speed::Standard,
                Some(0.0)
            ),
            Some(4.0)
        );
        assert_eq!(
            table.cost_with_report(
                "qwen3.8-flash-next",
                &usage(0, 0, 0, 0, 0),
                Speed::Standard,
                Some(0.0)
            ),
            None
        );
    }

    #[test]
    fn cost_with_report_lets_the_override_beat_the_report() {
        let mut table = PriceTable::embedded();
        table.set_overrides(flat("qwen3.8-flash-next", 1.0));
        let cost = table.cost_with_report(
            "qwen3.8-flash-next",
            &usage(1_000_000, 0, 0, 0, 0),
            Speed::Standard,
            Some(0.5),
        );
        assert_eq!(cost, Some(1.0));
    }

    #[test]
    fn a_user_price_tier_applies_above_its_own_threshold() {
        let mut table = PriceTable::embedded();
        table.set_overrides(tiered("qwen3.8-flash-next", 1.0, 50_000, 3.0));
        assert!(
            within(
                table.cost_usd(
                    "qwen3.8-flash-next",
                    &usage(50_000, 0, 0, 0, 0),
                    Speed::Standard
                ),
                0.05
            ),
            "the price at the threshold must stay the base one"
        );
        assert!(
            within(
                table.cost_usd(
                    "qwen3.8-flash-next",
                    &usage(50_001, 0, 0, 0, 0),
                    Speed::Standard
                ),
                50_001.0 * 3.0 / 1_000_000.0
            ),
            "the price above the threshold must be the tier one"
        );
        assert!(table.long_context("qwen3.8-flash-next", &usage(60_000, 0, 0, 0, 0)));
        assert!(!table.long_context("qwen3.8-flash-next", &usage(40_000, 0, 0, 0, 0)));
    }

    #[test]
    fn a_routed_override_tier_prices_the_bare_model_above_the_threshold() {
        let mut table = PriceTable::embedded();
        table.set_overrides(tiered("gateway/qwen3.8-flash-next", 0.5, 200_000, 1.5));
        assert!(
            within(
                table.cost_usd(
                    "qwen3.8-flash-next",
                    &usage(100_000, 0, 0, 0, 0),
                    Speed::Standard
                ),
                0.05
            ),
            "the routed base price must apply below the threshold"
        );
        let above = usage(200_001, 0, 0, 0, 0);
        assert!(
            within(
                table.cost_usd("qwen3.8-flash-next", &above, Speed::Standard),
                200_001.0 * 1.5 / 1_000_000.0
            ),
            "the routed tier must price the bare model above its threshold"
        );
        assert!(table.long_context("qwen3.8-flash-next", &above));
        assert_eq!(
            table.cost_with_report("qwen3.8-flash-next", &above, Speed::Standard, Some(9.0)),
            Some(200_001.0 * 1.5 / 1_000_000.0)
        );
    }

    #[test]
    fn an_override_row_prices_with_its_stored_tier_flag() {
        let mut table = PriceTable::embedded();
        table.set_overrides(tiered("qwen3.8-flash-next", 1.0, 100_000, 3.0));
        let tokens = usage(200_000, 0, 0, 0, 0);
        assert!(
            within(
                Some(table.cost_of_row(
                    "qwen3.8-flash-next",
                    &tokens,
                    &TokenUsage::default(),
                    Speed::Standard,
                    true,
                    0.0
                )),
                0.6
            ),
            "a row stored with the tier flag must use the tier price"
        );
        assert!(
            within(
                Some(table.cost_of_row(
                    "qwen3.8-flash-next",
                    &tokens,
                    &TokenUsage::default(),
                    Speed::Standard,
                    false,
                    0.0
                )),
                0.2
            ),
            "a row stored without the tier flag must use the base price"
        );
    }

    #[test]
    fn tiers_lists_user_tiers_beside_the_built_in_ones() {
        let mut table = PriceTable::embedded();
        table.set_overrides(tiered("qwen3.8-flash-next", 1.0, 200_000, 3.0));
        assert_eq!(
            table.tiers(),
            BTreeMap::from([
                ("claude-haiku-5-5".to_string(), 100_000),
                ("qwen3.8-flash-next".to_string(), 200_000),
            ])
        );
    }

    #[test]
    fn builtin_tier_reports_the_built_in_threshold_and_none_otherwise() {
        let table = PriceTable::embedded();
        let tier = table
            .builtin_tier("claude-haiku-5-5")
            .expect("haiku has a tier");
        assert_eq!(tier.above_prompt_tokens, 100_000);
        assert_eq!(tier.price.input, 0.50);
        assert_eq!(tier.price.output, 2.50);
        assert_eq!(tier.price.cache_read, 0.05);
        assert_eq!(tier.price.cache_write_5m, 0.625);
        assert_eq!(tier.price.cache_write_1h, 1.0);
        assert_eq!(table.builtin_tier("claude-opus-5-5"), None);
        assert_eq!(table.builtin_tier("qwen3.8-flash-next"), None);
        let mut table = PriceTable::embedded();
        table.set_overrides(tiered("claude-opus-5-5", 1.0, 200_000, 3.0));
        assert_eq!(
            table.builtin_tier("claude-opus-5-5"),
            None,
            "a user tier must not be reported as a built-in one"
        );
    }

    #[test]
    fn threshold_input_parses_whole_tokens_with_a_default() {
        assert_eq!(parse_threshold(""), Ok(DEFAULT_TIER_THRESHOLD));
        assert_eq!(parse_threshold("   "), Ok(DEFAULT_TIER_THRESHOLD));
        assert_eq!(parse_threshold(" 300000 "), Ok(300_000));
        assert_eq!(parse_threshold("200,000"), Ok(200_000));
        assert_eq!(parse_threshold("0"), Ok(0));
        assert_eq!(parse_threshold("abc"), Err(PriceInputError::NotANumber));
        assert_eq!(parse_threshold("-5"), Err(PriceInputError::NotANumber));
        assert_eq!(parse_threshold("1e9"), Err(PriceInputError::NotANumber));
        assert_eq!(
            parse_threshold("9223372036854775808"),
            Err(PriceInputError::TooLarge)
        );
    }
}
