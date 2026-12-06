use chrono::{DateTime, Utc};

use super::AnswerSpeed;
use crate::pricing::{Speed, TokenUsage};

const NO_OFFSET: i32 = i32::MIN;
const MIN_ANSWER_MS: i64 = 1_000;
const MIN_ANSWER_TOKENS: u64 = 200;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct StoredMessage {
    pub(super) at: i64,
    pub(super) model: u32,
    pub(super) speed: Speed,
    pub(super) usage: TokenUsage,
    pub(super) cost: Cost,
    pub(super) started_offset_ms: i32,
    pub(super) ended_offset_ms: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Cost {
    Priced,
    Reported(f32),
}

impl Cost {
    fn from_report(reported_cost: f64) -> Cost {
        if reported_cost.is_finite() && reported_cost > 0.0 {
            Cost::Reported(reported_cost as f32)
        } else {
            Cost::Priced
        }
    }

    pub(super) fn agent_priced(&self) -> bool {
        match self {
            Cost::Priced => false,
            Cost::Reported(usd) => *usd > 0.0,
        }
    }
}

impl StoredMessage {
    pub(super) fn new(
        at: DateTime<Utc>,
        model: u32,
        speed: Speed,
        usage: TokenUsage,
        reported_cost: f64,
        opened_at_ms: Option<i64>,
        completed_at_ms: Option<i64>,
    ) -> StoredMessage {
        let base_ms = at.timestamp() * 1_000;
        StoredMessage {
            at: at.timestamp(),
            model,
            speed,
            usage,
            cost: Cost::from_report(reported_cost),
            started_offset_ms: offset_from(base_ms, opened_at_ms),
            ended_offset_ms: offset_from(base_ms, completed_at_ms),
        }
    }

    pub(super) fn extend_to(&mut self, at: DateTime<Utc>) {
        let candidate = offset_from(self.at * 1_000, Some(at.timestamp_millis()));
        if candidate != NO_OFFSET && candidate > self.ended_offset_ms {
            self.ended_offset_ms = candidate;
        }
    }

    fn started_ms(&self) -> Option<i64> {
        self.moment(self.started_offset_ms)
    }

    fn ended_ms(&self) -> Option<i64> {
        self.moment(self.ended_offset_ms)
    }

    fn moment(&self, offset: i32) -> Option<i64> {
        (offset != NO_OFFSET).then(|| self.at * 1_000 + i64::from(offset))
    }

    pub(super) fn window_output(&self, from: i64, to: i64) -> f64 {
        match (self.started_ms(), self.ended_ms()) {
            (Some(started), Some(ended)) if ended > started => {
                let share = overlap_ms(started, ended, from, to) as f64 / (ended - started) as f64;
                self.usage.output as f64 * share
            }
            _ => {
                if self
                    .ended_ms()
                    .is_some_and(|ended| ended >= from && ended <= to)
                {
                    self.usage.output as f64
                } else {
                    0.0
                }
            }
        }
    }

    pub(super) fn reported_cost(&self) -> Option<f64> {
        match self.cost {
            Cost::Reported(usd) => Some(f64::from(usd)),
            Cost::Priced => None,
        }
    }
}

fn offset_from(base_ms: i64, at_ms: Option<i64>) -> i32 {
    let Some(at_ms) = at_ms else {
        return NO_OFFSET;
    };
    (at_ms - base_ms).clamp(i64::from(i32::MIN) + 1, i64::from(i32::MAX)) as i32
}

fn overlap_ms(started: i64, ended: i64, from: i64, to: i64) -> i64 {
    (ended.min(to) - started.max(from)).max(0)
}

pub(super) fn answer_speed_over<'a>(
    messages: impl Iterator<Item = &'a StoredMessage>,
    from: i64,
    to: i64,
) -> AnswerSpeed {
    let mut speed = AnswerSpeed::default();
    for message in messages {
        if message.usage.output < MIN_ANSWER_TOKENS {
            continue;
        }
        let (Some(started), Some(ended)) = (message.started_ms(), message.ended_ms()) else {
            continue;
        };
        if overlap_ms(started, ended, from, to) == 0 {
            continue;
        }
        let duration = ended - started;
        if duration < MIN_ANSWER_MS {
            continue;
        }
        speed.output_tokens += message.usage.output;
        speed.answer_ms += duration;
    }
    speed
}
