use std::collections::{BTreeMap, BTreeSet};

use super::message::StoredMessage;
use super::{Session, message_cost};
use crate::period::PeriodWindow;
use magic_island_pricing::model_name::model_label;
use magic_island_pricing::{CacheReads, ModelPricing, PriceLookup, PriceTable, TokenUsage};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spend {
    pub usd: f64,
    pub tokens: u64,
}

impl Spend {
    fn add(&mut self, other: Spend) {
        self.usd += other.usd;
        self.tokens += other.tokens;
    }

    fn total(labels: &[LabelSpend]) -> Spend {
        Spend {
            usd: labels.iter().map(|label| label.spend.usd).sum(),
            tokens: labels.iter().map(|label| label.spend.tokens).sum(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LabelSpend {
    pub label: String,
    pub spend: Spend,
}

#[derive(Debug, Default)]
pub struct WindowTally {
    pub today: Spend,
    pub week: Spend,
    pub today_labels: Vec<LabelSpend>,
    pub week_labels: Vec<LabelSpend>,
    pub models_seen: BTreeSet<String>,
    pub unpriced_models: BTreeSet<String>,
    pub reported_models: BTreeSet<String>,
}

#[derive(Clone, Copy)]
pub struct TallyWindows {
    pub today: PeriodWindow,
    pub week: PeriodWindow,
}

struct ModelWalk<'p> {
    label: String,
    pricing: ModelPricing<'p>,
    unknown_price: bool,
    seen: bool,
    unpriced: bool,
    reported: bool,
    today: Option<Spend>,
    week: Option<Spend>,
}

impl<'p> ModelWalk<'p> {
    fn new(prices: &'p PriceTable, model: &str) -> ModelWalk<'p> {
        ModelWalk {
            label: model_label(prices, model),
            pricing: prices.model_pricing(model),
            unknown_price: prices.lookup(model, &TokenUsage::default()) == PriceLookup::Unknown,
            seen: false,
            unpriced: false,
            reported: false,
            today: None,
            week: None,
        }
    }
}

impl Session {
    pub fn window_tally(
        &self,
        prices: &PriceTable,
        windows: TallyWindows,
        cache_reads: CacheReads,
    ) -> WindowTally {
        let floor = windows.week.start.timestamp();
        let mut walks: Vec<ModelWalk<'_>> = self
            .model_ids
            .iter()
            .map(|model| ModelWalk::new(prices, model))
            .collect();
        for message in self.stored_messages() {
            let walk = &mut walks[message.model as usize];
            walk.seen = true;
            if message.at >= floor {
                walk.unpriced |= walk.unknown_price && message.reported_cost().is_none();
                walk.reported |= message.cost.agent_priced();
            }
            if windows.today.contains_timestamp(message.at) {
                walk.today.get_or_insert_default().add(message_spend(
                    walk.pricing,
                    message,
                    cache_reads,
                ));
            }
            if windows.week.contains_timestamp(message.at) {
                walk.week.get_or_insert_default().add(message_spend(
                    walk.pricing,
                    message,
                    cache_reads,
                ));
            }
        }

        let mut today_labels: BTreeMap<String, Spend> = BTreeMap::new();
        let mut week_labels: BTreeMap<String, Spend> = BTreeMap::new();
        let mut models_seen = BTreeSet::new();
        let mut unpriced_models = BTreeSet::new();
        let mut reported_models = BTreeSet::new();
        for (model, index) in &self.model_indexes {
            let walk = &walks[*index as usize];
            if let Some(spend) = walk.today {
                today_labels
                    .entry(walk.label.clone())
                    .or_default()
                    .add(spend);
            }
            if let Some(spend) = walk.week {
                week_labels
                    .entry(walk.label.clone())
                    .or_default()
                    .add(spend);
            }
            if walk.seen {
                models_seen.insert(model.clone());
            }
            if walk.unpriced {
                unpriced_models.insert(model.clone());
            }
            if walk.reported {
                reported_models.insert(model.clone());
            }
        }
        models_seen.extend(self.all_totals().filter_map(|totals| totals.model.clone()));
        reported_models.extend(
            self.all_totals()
                .filter(|totals| totals.reported_cost > 0.0)
                .filter_map(|totals| totals.model.clone()),
        );

        let today_labels = label_spends(today_labels);
        let week_labels = label_spends(week_labels);
        WindowTally {
            today: Spend::total(&today_labels),
            week: Spend::total(&week_labels),
            today_labels,
            week_labels,
            models_seen,
            unpriced_models,
            reported_models,
        }
    }
}

fn message_spend(
    pricing: ModelPricing<'_>,
    message: &StoredMessage,
    cache_reads: CacheReads,
) -> Spend {
    Spend {
        usd: message_cost(pricing, message),
        tokens: cache_reads.tokens(&message.usage),
    }
}

fn label_spends(labels: BTreeMap<String, Spend>) -> Vec<LabelSpend> {
    labels
        .into_iter()
        .map(|(label, spend)| LabelSpend { label, spend })
        .collect()
}
