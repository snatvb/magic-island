use std::collections::BTreeSet;

use chrono::{DateTime, Utc};

use crate::pricing::PriceTable;
use crate::session::{AnswerSpeed, Provider, Session, SubagentRunning};
use crate::settings::SpeedWindow;

use super::speed::{running_speed, window_delta};
use super::threads::session_key;
use super::{SessionRow, short_model};

#[cfg(test)]
mod tests;

pub const MAX_ROWS: usize = 8;

pub(super) struct Candidate {
    pub(super) row: SessionRow,
    pub(super) running: bool,
    pub(super) running_agents: usize,
    pub(super) running_providers: BTreeSet<Provider>,
}

pub(super) fn thread_candidate(
    root: &Session,
    members: &[&Session],
    prices: &PriceTable,
    now: DateTime<Utc>,
    row_window: SpeedWindow,
) -> Candidate {
    let running_since = members
        .iter()
        .filter_map(|member| member.running_since(now))
        .min();
    let running_providers = members
        .iter()
        .filter(|member| member.running_since(now).is_some())
        .map(|member| member.provider())
        .collect();
    let thread_speed = members
        .iter()
        .fold(AnswerSpeed::default(), |total, member| {
            total.joined(&member.answer_speed_between(now - window_delta(row_window), now))
        });
    let children = running_children(root, members, prices, now, row_window);
    let own_turns = members
        .iter()
        .filter(|member| member.turn().running_since(now).is_some())
        .count();
    let sub_sessions = members
        .iter()
        .map(|member| member.running_sub_sessions(now).len())
        .sum::<usize>();
    let subagents = members
        .iter()
        .map(|member| member.running_subagents(now).len())
        .sum::<usize>();
    let running_agents =
        (own_turns + sub_sessions + subagents).max(usize::from(running_since.is_some()));
    Candidate {
        row: SessionRow {
            id: root.id().to_string(),
            provider: root.provider(),
            name: root.name(),
            model: root
                .model()
                .map_or_else(String::new, |model| short_model(prices, model)),
            cost_usd: members.iter().map(|member| member.cost_total(prices)).sum(),
            tokens_per_second: running_since.and(thread_speed.tokens_per_second()),
            running_since,
            last_activity: members
                .iter()
                .filter_map(|member| member.last_activity())
                .max(),
            children,
        },
        running: running_since.is_some(),
        running_agents,
        running_providers,
    }
}

fn running_children(
    root: &Session,
    members: &[&Session],
    prices: &PriceTable,
    now: DateTime<Utc>,
    row_window: SpeedWindow,
) -> Vec<SessionRow> {
    let root_key = session_key(root);
    let mut children: Vec<SessionRow> = members
        .iter()
        .filter(|member| session_key(member) != root_key)
        .filter(|member| member.running_since(now).is_some())
        .map(|member| member_row(member, prices, now, row_window))
        .collect();
    for member in members {
        children.extend(
            member
                .running_subagents(now)
                .into_iter()
                .map(|subagent| subagent_row(member, subagent, prices, now, row_window)),
        );
        children.extend(
            member
                .running_sub_sessions(now)
                .into_iter()
                .map(|sub_session| sub_session_row(member, sub_session, prices)),
        );
    }
    children.sort_by(|a, b| {
        a.running_since
            .cmp(&b.running_since)
            .then_with(|| (&a.provider, a.id.as_str()).cmp(&(&b.provider, b.id.as_str())))
    });
    children
}

fn subagent_row(
    member: &Session,
    subagent: SubagentRunning<'_>,
    prices: &PriceTable,
    now: DateTime<Utc>,
    row_window: SpeedWindow,
) -> SessionRow {
    SessionRow {
        id: format!("{}/{}", member.id(), subagent.agent),
        provider: member.provider(),
        name: subagent.name,
        model: subagent
            .model
            .map_or_else(String::new, |model| short_model(prices, model)),
        cost_usd: member.subagent_cost(subagent.agent, prices),
        tokens_per_second: member
            .subagent_answer_speed(subagent.agent, now - window_delta(row_window), now)
            .tokens_per_second(),
        running_since: Some(subagent.running_since),
        last_activity: subagent.last_activity,
        children: Vec::new(),
    }
}

fn sub_session_row(
    member: &Session,
    sub_session: SubagentRunning<'_>,
    prices: &PriceTable,
) -> SessionRow {
    SessionRow {
        id: format!("{}/{}", member.id(), sub_session.agent),
        provider: member.provider(),
        name: sub_session.name,
        model: sub_session
            .model
            .map_or_else(String::new, |model| short_model(prices, model)),
        cost_usd: member.sub_session_cost(sub_session.agent),
        tokens_per_second: None,
        running_since: Some(sub_session.running_since),
        last_activity: sub_session.last_activity,
        children: Vec::new(),
    }
}

fn member_row(
    member: &Session,
    prices: &PriceTable,
    now: DateTime<Utc>,
    row_window: SpeedWindow,
) -> SessionRow {
    SessionRow {
        id: member.id().to_string(),
        provider: member.provider(),
        name: member.name(),
        model: member
            .model()
            .map_or_else(String::new, |model| short_model(prices, model)),
        cost_usd: member.cost_total(prices),
        tokens_per_second: running_speed(member, now, row_window),
        running_since: member.running_since(now),
        last_activity: member.last_activity(),
        children: Vec::new(),
    }
}

pub(super) fn ordered_rows(mut candidates: Vec<Candidate>) -> Vec<SessionRow> {
    candidates.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| b.row.last_activity.cmp(&a.row.last_activity))
            .then_with(|| a.row.name.cmp(&b.row.name))
    });
    candidates.truncate(MAX_ROWS);
    candidates
        .into_iter()
        .map(|candidate| candidate.row)
        .collect()
}
