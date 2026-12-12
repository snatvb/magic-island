use chrono::{DateTime, TimeDelta, Utc};

use magic_island_domain::session::{AnswerSpeed, Session};
use magic_island_settings::SpeedWindow;

#[cfg(test)]
mod tests;

pub(super) fn running_speed(
    session: &Session,
    now: DateTime<Utc>,
    window: SpeedWindow,
) -> Option<f64> {
    session.running_since(now).and(
        session
            .answer_speed_between(now - window_delta(window), now)
            .tokens_per_second(),
    )
}

pub(super) fn member_speeds(
    member: &Session,
    now: DateTime<Utc>,
    window: SpeedWindow,
    row_window: SpeedWindow,
) -> impl Iterator<Item = f64> + '_ {
    let from = now - window_delta(window);
    let row_from = now - window_delta(row_window);
    let own = member.own_running_since(now).and_then(|since| {
        window_or_run_speed(
            member.own_answer_speed(from, now),
            member.own_answer_speed(since, now),
            member.own_answer_speed(row_from, now).answer_ms > 0,
        )
    });
    let subagents = member
        .running_subagents(now)
        .into_iter()
        .filter_map(move |subagent| {
            window_or_run_speed(
                member.subagent_answer_speed(subagent.agent, from, now),
                member.subagent_answer_speed(subagent.agent, subagent.running_since, now),
                member
                    .subagent_answer_speed(subagent.agent, row_from, now)
                    .answer_ms
                    > 0,
            )
        });
    own.into_iter().chain(subagents)
}

fn window_or_run_speed(
    window: AnswerSpeed,
    run: AnswerSpeed,
    answered_in_row: bool,
) -> Option<f64> {
    window
        .tokens_per_second()
        .or_else(|| answered_in_row.then_some(run.tokens_per_second())?)
}

pub(super) fn window_delta(window: SpeedWindow) -> TimeDelta {
    TimeDelta::seconds(window.seconds())
}
