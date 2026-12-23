use chrono::{DateTime, Utc};
use magic_island_pricing::TokenUsage;

use super::sql::{CallRow, StepRow};
use crate::protobuf::{Message, ProtoError};

const CREATED_FIELD: u32 = 1;
const FINISHED_FIELD: u32 = 8;
const SECONDS_FIELD: u32 = 1;
const NANOS_FIELD: u32 = 2;
const CALL_FIELD: u32 = 1;
const STEPS_FIELD: u32 = 2;
const MODEL_FIELD: u32 = 19;
const LABEL_FIELD: u32 = 21;
const USAGE_FIELD: u32 = 4;
const USAGE_INPUT_FIELD: u32 = 2;
const USAGE_OUTPUT_FIELD: u32 = 3;
const USAGE_CACHE_WRITE_FIELD: u32 = 4;
const USAGE_CACHE_READ_FIELD: u32 = 5;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Times {
    pub created: Option<DateTime<Utc>>,
    pub finished: Option<DateTime<Utc>>,
}

impl Times {
    pub fn last(&self) -> Option<DateTime<Utc>> {
        self.finished.or(self.created)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub idx: i64,
    pub kind: i64,
    pub status: i64,
    pub times: Times,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Call {
    pub idx: i64,
    pub steps: Vec<i64>,
    pub model: Option<String>,
    pub label: Option<String>,
    pub usage: TokenUsage,
}

pub fn step(row: &StepRow) -> Result<Step, ProtoError> {
    let times = match &row.metadata {
        Some(bytes) => times(bytes)?,
        None => Times::default(),
    };
    Ok(Step {
        idx: row.idx,
        kind: row.kind,
        status: row.status,
        times,
    })
}

fn times(bytes: &[u8]) -> Result<Times, ProtoError> {
    let message = Message::parse(bytes)?;
    Ok(Times {
        created: clock(&message, CREATED_FIELD)?,
        finished: clock(&message, FINISHED_FIELD)?,
    })
}

fn clock(message: &Message, number: u32) -> Result<Option<DateTime<Utc>>, ProtoError> {
    let Some(clock) = message.message(number)? else {
        return Ok(None);
    };
    let Some(seconds) = clock.varint(SECONDS_FIELD) else {
        return Ok(None);
    };
    let nanos = clock.varint(NANOS_FIELD).unwrap_or(0);
    let seconds = i64::try_from(seconds).map_err(|_| ProtoError::OutOfRange)?;
    let nanos = u32::try_from(nanos).map_err(|_| ProtoError::OutOfRange)?;
    DateTime::from_timestamp(seconds, nanos)
        .map(Some)
        .ok_or(ProtoError::OutOfRange)
}

pub fn call(row: &CallRow) -> Result<Call, ProtoError> {
    let message = Message::parse(row.data.as_deref().unwrap_or(&[]))?;
    let steps = message
        .varints(STEPS_FIELD)?
        .into_iter()
        .map(|step| i64::try_from(step).map_err(|_| ProtoError::OutOfRange))
        .collect::<Result<Vec<_>, _>>()?;
    let inner = message.message(CALL_FIELD)?;
    let (model, label, usage) = match inner {
        Some(inner) => (
            non_empty(inner.string(MODEL_FIELD)?),
            non_empty(inner.string(LABEL_FIELD)?),
            usage(&inner)?,
        ),
        None => (None, None, TokenUsage::default()),
    };
    Ok(Call {
        idx: row.idx,
        steps,
        model,
        label,
        usage,
    })
}

fn non_empty(text: Option<&str>) -> Option<String> {
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

fn usage(call: &Message) -> Result<TokenUsage, ProtoError> {
    let Some(usage) = call.message(USAGE_FIELD)? else {
        return Ok(TokenUsage::default());
    };
    Ok(TokenUsage {
        input: count(&usage, USAGE_INPUT_FIELD),
        output: count(&usage, USAGE_OUTPUT_FIELD),
        cache_read: count(&usage, USAGE_CACHE_READ_FIELD),
        cache_write_5m: count(&usage, USAGE_CACHE_WRITE_FIELD),
        cache_write_1h: 0,
    })
}

fn count(usage: &Message, number: u32) -> u64 {
    usage.varint(number).unwrap_or(0)
}
