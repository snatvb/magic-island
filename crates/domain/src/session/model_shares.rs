use std::collections::BTreeMap;

use chrono::{DateTime, Utc};

use super::Session;
use magic_island_pricing::CacheReads;
use magic_island_pricing::PriceTable;
use magic_island_pricing::model_name::model_label;

impl Session {
    pub fn cost_by_model_between(
        &self,
        prices: &PriceTable,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
    ) -> Vec<(String, f64)> {
        let (from, to) = (from.timestamp(), to.timestamp());
        let mut totals: BTreeMap<String, f64> = BTreeMap::new();
        for (model, usd) in self.costs_by_model(prices, |at| at >= from && at < to) {
            *totals.entry(model_label(prices, model)).or_default() += usd;
        }
        totals.into_iter().collect()
    }

    pub fn tokens_by_model_between(
        &self,
        prices: &PriceTable,
        from: DateTime<Utc>,
        to: DateTime<Utc>,
        cache_reads: CacheReads,
    ) -> Vec<(String, u64)> {
        let (from, to) = (from.timestamp(), to.timestamp());
        let mut totals: BTreeMap<String, u64> = BTreeMap::new();
        for message in self
            .stored_messages()
            .filter(|message| message.at >= from && message.at < to)
        {
            let model = self.model_ids[message.model as usize].as_str();
            *totals.entry(model_label(prices, model)).or_default() +=
                cache_reads.tokens(&message.usage);
        }
        totals.into_iter().collect()
    }
}
