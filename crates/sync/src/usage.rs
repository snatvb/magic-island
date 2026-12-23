use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

use magic_island_domain::period::UsagePeriod;
use magic_island_island::usage::{
    CostByType, ModelUsage, ProviderUsage, TokenTotals, TypeSplit, UsageParts, UsagePoint,
};

use crate::state::{UnixMillis, known_provider};

#[cfg(test)]
mod tests;

#[derive(Serialize, Deserialize)]
#[serde(remote = "UsagePeriod")]
enum PeriodWord {
    #[serde(rename = "24h")]
    Hours24,
    #[serde(rename = "7d")]
    Days7,
    #[serde(rename = "30d")]
    Days30,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct UsageWish {
    #[serde(with = "PeriodWord")]
    pub period: UsagePeriod,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct UsageState {
    #[serde(with = "PeriodWord")]
    period: UsagePeriod,
    complete: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    savings: f64,
    points: Vec<PointState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    models: Vec<ModelState>,
}

#[derive(Serialize, Deserialize)]
struct PointState {
    start: UnixMillis,
    local: NaiveDateTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    agents: Option<Vec<AgentState>>,
}

#[derive(Serialize, Deserialize)]
struct AgentState {
    provider: String,
    #[serde(flatten)]
    used: UsedState,
}

#[derive(Serialize, Deserialize)]
struct ModelState {
    label: String,
    provider: String,
    #[serde(flatten)]
    used: UsedState,
}

#[derive(Serialize, Deserialize)]
struct UsedState {
    #[serde(default, skip_serializing_if = "is_zero")]
    usd: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    tokens: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    cost: CostState,
    #[serde(default, skip_serializing_if = "is_zero")]
    split: TokenState,
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct CostState {
    #[serde(skip_serializing_if = "is_zero")]
    input: f64,
    #[serde(skip_serializing_if = "is_zero")]
    output: f64,
    #[serde(skip_serializing_if = "is_zero")]
    cache_write: f64,
    #[serde(skip_serializing_if = "is_zero")]
    cache_read: f64,
    #[serde(skip_serializing_if = "is_zero")]
    reported: f64,
}

#[derive(Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct TokenState {
    #[serde(skip_serializing_if = "is_zero")]
    input: u64,
    #[serde(skip_serializing_if = "is_zero")]
    output: u64,
    #[serde(skip_serializing_if = "is_zero")]
    cache_write: u64,
    #[serde(skip_serializing_if = "is_zero")]
    cache_read: u64,
}

fn is_zero<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl UsageState {
    pub fn of(parts: &UsageParts) -> UsageState {
        UsageState {
            period: parts.period,
            complete: parts.complete,
            savings: parts.cache_savings_usd,
            points: parts.points.iter().map(PointState::of).collect(),
            models: parts.models.iter().map(ModelState::of).collect(),
        }
    }

    pub fn into_known_parts(self) -> UsageParts {
        let points = self.points.into_iter().map(PointState::into_point);
        let models = self.models.into_iter();
        UsageParts {
            period: self.period,
            complete: self.complete,
            points: points.collect(),
            models: models.filter_map(ModelState::into_known_model).collect(),
            cache_savings_usd: self.savings,
        }
    }
}

impl PointState {
    fn of(point: &UsagePoint) -> PointState {
        let agents = point.providers.as_ref();
        PointState {
            start: UnixMillis::of(point.start),
            local: point.start_local,
            agents: agents.map(|used| used.iter().map(AgentState::of).collect()),
        }
    }

    fn into_point(self) -> UsagePoint {
        let known = |agents: Vec<AgentState>| {
            let agents = agents.into_iter();
            agents.filter_map(AgentState::into_known_usage).collect()
        };
        UsagePoint {
            start: self.start.0,
            start_local: self.local,
            providers: self.agents.map(known),
        }
    }
}

impl AgentState {
    fn of(usage: &ProviderUsage) -> AgentState {
        AgentState {
            provider: usage.provider.key().to_string(),
            used: UsedState::of(usage.usd, usage.processed_tokens, &usage.split),
        }
    }

    fn into_known_usage(self) -> Option<ProviderUsage> {
        Some(ProviderUsage {
            provider: known_provider(&self.provider)?,
            usd: self.used.usd,
            processed_tokens: self.used.tokens,
            split: self.used.into_split(),
        })
    }
}

impl ModelState {
    fn of(model: &ModelUsage) -> ModelState {
        ModelState {
            label: model.label.clone(),
            provider: model.provider.key().to_string(),
            used: UsedState::of(model.usd, model.processed_tokens, &model.split),
        }
    }

    fn into_known_model(self) -> Option<ModelUsage> {
        Some(ModelUsage {
            provider: known_provider(&self.provider)?,
            label: self.label,
            usd: self.used.usd,
            processed_tokens: self.used.tokens,
            split: self.used.into_split(),
        })
    }
}

impl UsedState {
    fn of(usd: f64, tokens: u64, split: &TypeSplit) -> UsedState {
        UsedState {
            usd,
            tokens,
            cost: CostState {
                input: split.cost.input,
                output: split.cost.output,
                cache_write: split.cost.cache_write,
                cache_read: split.cost.cache_read,
                reported: split.cost.agent_reported,
            },
            split: TokenState {
                input: split.tokens.input,
                output: split.tokens.output,
                cache_write: split.tokens.cache_write,
                cache_read: split.tokens.cache_read,
            },
        }
    }

    fn into_split(self) -> TypeSplit {
        TypeSplit {
            cost: CostByType {
                input: self.cost.input,
                output: self.cost.output,
                cache_write: self.cost.cache_write,
                cache_read: self.cost.cache_read,
                agent_reported: self.cost.reported,
            },
            tokens: TokenTotals {
                input: self.split.input,
                output: self.split.output,
                cache_write: self.split.cache_write,
                cache_read: self.split.cache_read,
            },
        }
    }
}
