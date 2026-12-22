use std::collections::BTreeSet;

use chrono::{DateTime, SubsecRound, Utc};
use serde::{Deserialize, Serialize};

use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{Collapsed, IslandSnapshot, LimitRings, LimitShare, SessionRow, Share};
use magic_island_settings::Choice;

#[cfg(test)]
mod tests;

const MILLISECOND_DIGITS: u16 = 3;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineState {
    collapsed: CollapsedState,
    #[serde(skip_serializing_if = "Option::is_none")]
    live_speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    combined_speed: Option<f64>,
    period: PeriodWord,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rows: Vec<RowState>,
    today_usd: f64,
    week_usd: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    month_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    today_models: Vec<ShareState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    today_agents: Vec<ShareState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    week_models: Vec<ShareState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    week_agents: Vec<ShareState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    month_models: Vec<ShareState>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    month_agents: Vec<ShareState>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    unpriced_models: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    models_seen: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    reported_models: BTreeSet<String>,
}

impl MachineState {
    pub fn of(snapshot: &IslandSnapshot) -> MachineState {
        MachineState {
            collapsed: CollapsedState::of(&snapshot.collapsed),
            live_speed: snapshot.live_tokens_per_second,
            combined_speed: snapshot.combined,
            period: PeriodWord(snapshot.period),
            rows: snapshot.rows.iter().map(RowState::of).collect(),
            today_usd: snapshot.today_usd,
            week_usd: snapshot.week_usd,
            month_usd: snapshot.month_usd,
            today_models: share_states(&snapshot.today_models),
            today_agents: share_states(&snapshot.today_agents),
            week_models: share_states(&snapshot.week_models),
            week_agents: share_states(&snapshot.week_agents),
            month_models: share_states(&snapshot.month_models),
            month_agents: share_states(&snapshot.month_agents),
            unpriced_models: snapshot.unpriced_models.clone(),
            models_seen: snapshot.models_seen.clone(),
            reported_models: snapshot.reported_models.clone(),
        }
    }

    pub fn into_snapshot(self) -> IslandSnapshot {
        IslandSnapshot {
            collapsed: self.collapsed.into_collapsed(),
            live_tokens_per_second: self.live_speed,
            combined: self.combined_speed,
            period: self.period.0,
            rows: known_rows(self.rows),
            limit_groups: Vec::new(),
            rings: LimitRings::default(),
            today_usd: self.today_usd,
            week_usd: self.week_usd,
            month_usd: self.month_usd,
            today_models: shares(self.today_models),
            today_agents: shares(self.today_agents),
            week_models: shares(self.week_models),
            week_agents: shares(self.week_agents),
            month_models: shares(self.month_models),
            month_agents: shares(self.month_agents),
            unpriced_models: self.unpriced_models,
            models_seen: self.models_seen,
            reported_models: self.reported_models,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CollapsedState {
    Running {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        providers: Vec<String>,
        usd: f64,
        count: usize,
    },
    Idle {
        #[serde(skip_serializing_if = "Option::is_none")]
        usd: Option<f64>,
    },
}

impl CollapsedState {
    fn of(collapsed: &Collapsed) -> CollapsedState {
        match collapsed {
            Collapsed::Running {
                providers,
                total_usd,
                count,
            } => CollapsedState::Running {
                providers: providers
                    .iter()
                    .map(|provider| provider.key().to_string())
                    .collect(),
                usd: *total_usd,
                count: *count,
            },
            Collapsed::Idle { usd } => CollapsedState::Idle { usd: *usd },
        }
    }

    fn into_collapsed(self) -> Collapsed {
        match self {
            CollapsedState::Running {
                providers,
                usd,
                count,
            } => Collapsed::Running {
                providers: providers
                    .iter()
                    .filter_map(|key| known_provider(key))
                    .collect(),
                total_usd: usd,
                count,
            },
            CollapsedState::Idle { usd } => Collapsed::Idle { usd },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct RowState {
    id: String,
    provider: String,
    name: String,
    model: String,
    usd: f64,
    tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    speed: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    running_since: Option<UnixMillis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_activity: Option<UnixMillis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    week_limit_share: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    five_hour_limit_share: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    children: Vec<RowState>,
}

impl RowState {
    fn of(row: &SessionRow) -> RowState {
        RowState {
            id: row.id.clone(),
            provider: row.provider.key().to_string(),
            name: row.name.clone(),
            model: row.model.clone(),
            usd: row.cost_usd,
            tokens: row.tokens,
            speed: row.tokens_per_second,
            running_since: row.running_since.map(UnixMillis::of),
            last_activity: row.last_activity.map(UnixMillis::of),
            week_limit_share: row.limit_share.week,
            five_hour_limit_share: row.limit_share.five_hour,
            children: row.children.iter().map(RowState::of).collect(),
        }
    }

    fn into_known_row(self) -> Option<SessionRow> {
        Some(SessionRow {
            provider: known_provider(&self.provider)?,
            id: self.id,
            name: self.name,
            model: self.model,
            cost_usd: self.usd,
            tokens: self.tokens,
            tokens_per_second: self.speed,
            running_since: self.running_since.map(|instant| instant.0),
            last_activity: self.last_activity.map(|instant| instant.0),
            limit_share: LimitShare {
                week: self.week_limit_share,
                five_hour: self.five_hour_limit_share,
            },
            children: known_rows(self.children),
        })
    }
}

fn known_rows(rows: Vec<RowState>) -> Vec<SessionRow> {
    rows.into_iter()
        .filter_map(RowState::into_known_row)
        .collect()
}

fn known_provider(key: &str) -> Option<Provider> {
    Provider::ALL
        .into_iter()
        .find(|provider| provider.key() == key)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ShareState {
    label: String,
    provider: String,
    usd: f64,
    tokens: u64,
}

fn share_states(shares: &[Share]) -> Vec<ShareState> {
    shares
        .iter()
        .map(|share| ShareState {
            label: share.label.clone(),
            provider: share.provider.key().to_string(),
            usd: share.usd,
            tokens: share.tokens,
        })
        .collect()
}

fn shares(states: Vec<ShareState>) -> Vec<Share> {
    states
        .into_iter()
        .filter_map(|state| {
            Some(Share {
                label: state.label,
                provider: known_provider(&state.provider)?,
                usd: state.usd,
                tokens: state.tokens,
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "&'static str", try_from = "String")]
struct PeriodWord(Period);

impl From<PeriodWord> for &'static str {
    fn from(period: PeriodWord) -> &'static str {
        period.0.word()
    }
}

impl TryFrom<String> for PeriodWord {
    type Error = String;

    fn try_from(word: String) -> Result<PeriodWord, String> {
        Period::of_word(&word)
            .map(PeriodWord)
            .ok_or_else(|| format!("unknown period {word:?}"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(into = "i64", try_from = "i64")]
struct UnixMillis(DateTime<Utc>);

impl UnixMillis {
    fn of(at: DateTime<Utc>) -> UnixMillis {
        UnixMillis(at.trunc_subsecs(MILLISECOND_DIGITS))
    }
}

impl From<UnixMillis> for i64 {
    fn from(instant: UnixMillis) -> i64 {
        instant.0.timestamp_millis()
    }
}

impl TryFrom<i64> for UnixMillis {
    type Error = String;

    fn try_from(millis: i64) -> Result<UnixMillis, String> {
        DateTime::from_timestamp_millis(millis)
            .map(UnixMillis)
            .ok_or_else(|| format!("instant {millis} is out of range"))
    }
}
