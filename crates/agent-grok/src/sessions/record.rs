use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Meta {
    pub(crate) title: Option<String>,
    pub(crate) workspace_paths: Option<Vec<String>>,
    pub(crate) created_at_ms: Option<i64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Usage {
    #[serde(default)]
    pub(crate) turns: Vec<Turn>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Turn {
    pub(crate) turn_id: Option<String>,
    pub(crate) ended_at: Option<String>,
    pub(crate) primary_model_id: Option<String>,
    pub(crate) model_usage: Option<BTreeMap<String, Counters>>,
    #[serde(flatten)]
    pub(crate) counters: Counters,
}

impl Turn {
    pub(crate) fn ended(&self) -> Option<DateTime<Utc>> {
        let text = self.ended_at.as_deref()?;
        DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|at| at.with_timezone(&Utc))
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Counters {
    pub(crate) input_tokens: Option<u64>,
    pub(crate) output_tokens: Option<u64>,
    pub(crate) cached_read_tokens: Option<u64>,
    pub(crate) cache_creation_tokens: Option<u64>,
    pub(crate) model_calls: Option<u64>,
}

impl Counters {
    pub(crate) fn has_tokens(&self) -> bool {
        self.input_tokens.is_some()
            || self.output_tokens.is_some()
            || self.cached_read_tokens.is_some()
            || self.cache_creation_tokens.is_some()
    }
}
