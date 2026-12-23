use chrono::{DateTime, Utc};
use magic_island_domain::session::{AnswerRecord, Lane, SessionEvent};
use magic_island_domain::turn::TurnEvent;
use magic_island_pricing::Speed;

use super::decode::{Call, Step};

const PROMPT_STEP: i64 = 14;
const ANSWER_STEP: i64 = 15;
const DONE_STATUS: i64 = 3;

pub struct Answers {
    pub events: Vec<SessionEvent>,
    pub warnings: Vec<String>,
}

pub fn turn_events(steps: &[Step], calls: &[Call]) -> Vec<TurnEvent> {
    let mut opened = false;
    let mut events = Vec::new();
    for step in steps {
        let Some(event) = turn_event(step, calls, opened) else {
            continue;
        };
        opened |= matches!(event, TurnEvent::Open(_));
        events.push(event);
    }
    events
}

fn turn_event(step: &Step, calls: &[Call], opened: bool) -> Option<TurnEvent> {
    if step.kind == PROMPT_STEP {
        return step.times.created.map(TurnEvent::Open);
    }
    if !opened {
        return None;
    }
    match closing_time(step, calls) {
        Some(finished) => Some(TurnEvent::Close(finished)),
        None => step.times.last().map(TurnEvent::Touch),
    }
}

fn closing_time(step: &Step, calls: &[Call]) -> Option<DateTime<Utc>> {
    let names_only_itself = calls.iter().any(|call| call.steps == [step.idx]);
    let done_answer = step.kind == ANSWER_STEP && step.status == DONE_STATUS;
    if done_answer && names_only_itself {
        step.times.finished
    } else {
        None
    }
}

pub fn answers(
    conversation: &str,
    steps: &[Step],
    calls: &[Call],
    models: &[Option<String>],
) -> Answers {
    let mut answers = Answers {
        events: Vec::new(),
        warnings: Vec::new(),
    };
    for (call, model) in calls.iter().zip(models) {
        let Some(step) = answer_step(call, steps) else {
            continue;
        };
        let Some(at) = step.times.last() else {
            continue;
        };
        let Some(model) = model else {
            answers.warnings.push(format!(
                "antigravity: model unknown for call {} in conversation {conversation}, row skipped",
                call.idx
            ));
            continue;
        };
        answers.events.push(SessionEvent::Answer(AnswerRecord {
            lane: Lane::Main,
            key: format!("{conversation}:{}", call.idx),
            at,
            model: model.clone(),
            speed: Speed::Standard,
            usage: call.usage,
            reported_cost: None,
            started: step.times.created,
            completed: step.times.finished,
        }));
    }
    answers
}

fn answer_step<'a>(call: &Call, steps: &'a [Step]) -> Option<&'a Step> {
    let first = *call.steps.first()?;
    steps
        .iter()
        .find(|step| step.idx == first && step.kind == ANSWER_STEP)
}
