use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{DateTime, Datelike, NaiveDate, TimeDelta, TimeZone, Utc};

use crate::ledger::{Ledger, LedgerRow, day_bounds, row_cost, summarize_day};
use crate::limits::{LimitKind, LimitWindow, PaceVerdict, most_spent, pace};
use crate::pricing::PriceTable;
use crate::session::{AnswerSpeed, Provider, Session, SubagentRunning};
use crate::settings::{SpeedWindow, SpeedWindows};

pub const MAX_ROWS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum Collapsed {
    Running {
        providers: Vec<Provider>,
        total_usd: f64,
        count: usize,
    },
    Idle {
        today_usd: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub provider: Provider,
    pub name: String,
    pub model: String,
    pub cost_usd: f64,
    pub tokens_per_second: Option<f64>,
    pub running_since: Option<DateTime<Utc>>,
    pub last_activity: Option<DateTime<Utc>>,
    pub children: Vec<SessionRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitBar {
    pub kind: LimitKind,
    pub remaining_percent: f64,
    pub time_left_percent: f64,
    pub verdict: PaceVerdict,
    pub resets_at: DateTime<Utc>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitRing {
    pub kind: LimitKind,
    pub used_percent: f64,
    pub time_left_percent: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LimitRings {
    pub five_hour: Option<LimitRing>,
    pub week: Option<LimitRing>,
    pub fuller: Option<LimitRing>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub label: String,
    pub usd: f64,
    pub tokens: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IslandSnapshot {
    pub collapsed: Collapsed,
    pub live_tokens_per_second: Option<f64>,
    pub combined: Option<f64>,
    pub rows: Vec<SessionRow>,
    pub hidden_rows: usize,
    pub bars: Vec<LimitBar>,
    pub model_bars: Vec<LimitBar>,
    pub rings: LimitRings,
    pub today_usd: f64,
    pub week_usd: f64,
    pub month_usd: Option<f64>,
    pub today_models: Vec<Share>,
    pub today_agents: Vec<Share>,
    pub week_models: Vec<Share>,
    pub week_agents: Vec<Share>,
    pub month_models: Vec<Share>,
    pub month_agents: Vec<Share>,
    pub unpriced_models: BTreeSet<String>,
    pub models_seen: BTreeSet<String>,
    pub reported_models: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionLink {
    pub child: (Provider, String),
    pub parent: (Provider, String),
}

struct Candidate {
    row: SessionRow,
    running: bool,
    running_agents: usize,
    running_providers: BTreeSet<Provider>,
}

type SessionKey<'s> = (Provider, &'s str);

fn session_key(session: &Session) -> SessionKey<'_> {
    (session.provider(), session.id())
}

struct ThreadGraph<'s> {
    sessions: &'s [&'s Session],
    index: HashMap<SessionKey<'s>, usize>,
    parent_of: HashMap<SessionKey<'s>, SessionKey<'s>>,
    eligible: Vec<bool>,
    top: HashMap<SessionKey<'s>, Option<usize>>,
}

impl<'s> ThreadGraph<'s> {
    fn eligible_at(&self, key: &SessionKey<'s>) -> Option<usize> {
        self.index
            .get(key)
            .copied()
            .filter(|&position| self.eligible[position])
    }

    fn cycle_root(&self, cycle: &[SessionKey<'s>]) -> Option<usize> {
        cycle
            .iter()
            .filter_map(|key| self.eligible_at(key))
            .min_by_key(|&position| session_key(self.sessions[position]))
    }

    fn topmost_eligible(&mut self, start: SessionKey<'s>) -> Option<usize> {
        let mut walked: Vec<SessionKey<'s>> = Vec::new();
        let mut on_walk: HashMap<SessionKey<'s>, usize> = HashMap::new();
        let mut current = start;
        let mut above = loop {
            if let Some(&known) = self.top.get(&current) {
                break known;
            }
            if let Some(&entry) = on_walk.get(&current) {
                let root = self.cycle_root(&walked[entry..]);
                for key in walked.drain(entry..) {
                    self.top.insert(key, root);
                }
                break root;
            }
            on_walk.insert(current, walked.len());
            walked.push(current);
            match self.parent_of.get(&current) {
                Some(&parent) => current = parent,
                None => break None,
            }
        };
        for key in walked.into_iter().rev() {
            above = above.or(self.eligible_at(&key));
            self.top.insert(key, above);
        }
        self.top.get(&start).copied().flatten()
    }
}

fn thread_roots<'s>(
    sessions: &'s [&'s Session],
    links: &'s [SessionLink],
    week_start: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Vec<Option<usize>> {
    let mut graph = ThreadGraph {
        sessions,
        index: sessions
            .iter()
            .enumerate()
            .map(|(position, session)| (session_key(session), position))
            .collect(),
        parent_of: links
            .iter()
            .map(|link| {
                (
                    (link.child.0, link.child.1.as_str()),
                    (link.parent.0, link.parent.1.as_str()),
                )
            })
            .collect(),
        eligible: sessions
            .iter()
            .map(|session| {
                session.running_since(now).is_some()
                    || session.last_activity().is_some_and(|at| at >= week_start)
            })
            .collect(),
        top: HashMap::new(),
    };
    (0..sessions.len())
        .map(|position| {
            if !graph.eligible[position] {
                return None;
            }
            graph
                .topmost_eligible(session_key(sessions[position]))
                .or(Some(position))
        })
        .collect()
}

fn thread_candidate(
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

fn running_speed(session: &Session, now: DateTime<Utc>, window: SpeedWindow) -> Option<f64> {
    session.running_since(now).and(
        session
            .answer_speed_between(now - window_delta(window), now)
            .tokens_per_second(),
    )
}

fn member_speeds(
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

fn window_delta(window: SpeedWindow) -> TimeDelta {
    TimeDelta::seconds(window.seconds())
}

pub fn short_model(prices: &PriceTable, model_id: &str) -> String {
    if let Some(family) = prices.family_of(model_id) {
        return family.to_string();
    }
    model_id
        .rsplit_once('/')
        .map_or_else(|| model_id.to_string(), |(_, tail)| tail.to_string())
}

pub fn build_snapshot<'a, Tz: TimeZone>(
    sessions: impl IntoIterator<Item = &'a Session>,
    links: &[SessionLink],
    prices: &PriceTable,
    limits: &[LimitWindow],
    now: DateTime<Utc>,
    tz: &Tz,
    windows: SpeedWindows,
) -> IslandSnapshot {
    let today = now.with_timezone(tz).date_naive();
    let day_start = day_bounds(today, tz).0;
    let day_end = day_bounds(add_days(today, 1), tz).0;
    let days_from_monday = i64::from(today.weekday().num_days_from_monday());
    let week_start = week_start(now, tz);
    let week_end = day_bounds(add_days(today, 7 - days_from_monday), tz).0;

    let mut candidates: Vec<Candidate> = Vec::new();
    let mut today_usd = 0.0;
    let mut week_usd = 0.0;
    let mut unpriced_models = BTreeSet::new();
    let mut models_seen = BTreeSet::new();
    let mut reported_models = BTreeSet::new();
    let mut today_by_model: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut week_by_model: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut today_by_agent: BTreeMap<&'static str, (f64, u64)> = BTreeMap::new();
    let mut week_by_agent: BTreeMap<&'static str, (f64, u64)> = BTreeMap::new();

    let all: Vec<&Session> = sessions.into_iter().collect();
    let visible: Vec<&Session> = all
        .iter()
        .copied()
        .filter(|session| !session.hidden())
        .collect();
    let roots = thread_roots(&visible, links, week_start, now);
    let mut members: Vec<Vec<&Session>> = vec![Vec::new(); visible.len()];
    for session in &all {
        let today_shares = session.cost_by_model_between(prices, day_start, day_end);
        let week_shares = session.cost_by_model_between(prices, week_start, week_end);
        let today_tokens = session.tokens_by_model_between(day_start, day_end);
        let week_tokens = session.tokens_by_model_between(week_start, week_end);
        let today: f64 = today_shares.iter().map(|(_, usd)| usd).sum();
        let week: f64 = week_shares.iter().map(|(_, usd)| usd).sum();
        let today_agent_tokens: u64 = today_tokens.iter().map(|(_, tokens)| tokens).sum();
        let week_agent_tokens: u64 = week_tokens.iter().map(|(_, tokens)| tokens).sum();
        today_usd += today;
        week_usd += week;
        let agent = match session.provider() {
            Provider::Claude => "Claude",
            Provider::OpenCode => "OpenCode",
        };
        add_agent_share(&mut today_by_agent, agent, today, today_agent_tokens);
        add_agent_share(&mut week_by_agent, agent, week, week_agent_tokens);
        add_model_shares(&mut today_by_model, prices, &today_shares);
        add_model_shares(&mut week_by_model, prices, &week_shares);
        add_model_tokens(&mut today_by_model, prices, &today_tokens);
        add_model_tokens(&mut week_by_model, prices, &week_tokens);
        unpriced_models.extend(session.unpriced_models(prices, week_start));
        models_seen.extend(session.models_seen());
        reported_models.extend(session.reported_models(week_start));
    }
    for (session, root) in visible.iter().zip(roots) {
        if let Some(root) = root {
            members[root].push(session);
        }
    }
    let mut combined: Option<f64> = None;
    for (root, thread) in visible.iter().zip(&members) {
        if thread.is_empty() {
            continue;
        }
        let candidate = thread_candidate(root, thread, prices, now, windows.row);
        let is_today = candidate.running
            || candidate
                .row
                .last_activity
                .is_some_and(|at| at >= day_start && at < day_end);
        if is_today {
            for &member in thread {
                for speed in member_speeds(member, now, windows.island, windows.row) {
                    combined = Some(combined.unwrap_or(0.0) + speed);
                }
            }
            candidates.push(candidate);
        }
    }

    let running_count: usize = candidates
        .iter()
        .filter(|candidate| candidate.running)
        .map(|candidate| candidate.running_agents)
        .sum();
    let collapsed = if running_count > 0 {
        Collapsed::Running {
            providers: candidates
                .iter()
                .filter(|candidate| candidate.running)
                .flat_map(|candidate| candidate.running_providers.iter().copied())
                .collect::<BTreeSet<Provider>>()
                .into_iter()
                .collect(),
            total_usd: candidates
                .iter()
                .filter(|candidate| candidate.running)
                .map(|candidate| candidate.row.cost_usd)
                .sum(),
            count: running_count,
        }
    } else {
        Collapsed::Idle { today_usd }
    };

    let live_tokens_per_second = (running_count > 0)
        .then(|| {
            let window = window_delta(windows.island);
            visible
                .iter()
                .map(|session| session.overlap_weighted_output_tokens_between(now - window, now))
                .sum::<f64>()
        })
        .filter(|tokens| *tokens > 0.0)
        .map(|tokens| tokens / windows.island.seconds() as f64);

    candidates.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| b.row.last_activity.cmp(&a.row.last_activity))
            .then_with(|| a.row.name.cmp(&b.row.name))
    });
    let hidden_rows = candidates.len().saturating_sub(MAX_ROWS);
    candidates.truncate(MAX_ROWS);
    let rows: Vec<SessionRow> = candidates
        .into_iter()
        .map(|candidate| candidate.row)
        .collect();

    let bars = [LimitKind::FiveHour, LimitKind::SevenDay]
        .into_iter()
        .filter_map(|kind| {
            limits
                .iter()
                .find(|window| window.kind == kind)
                .map(|window| limit_bar(window, now))
        })
        .collect();
    let model_bars = limits
        .iter()
        .filter(|window| matches!(window.kind, LimitKind::SevenDayModel(_)))
        .map(|window| limit_bar(window, now))
        .collect();

    let ring_of = |kind: LimitKind| -> Option<LimitRing> {
        let same_kind: Vec<LimitWindow> = limits
            .iter()
            .filter(|window| window.kind == kind)
            .cloned()
            .collect();
        most_spent(&same_kind).map(|window| limit_ring(window, now))
    };
    let rings = LimitRings {
        five_hour: ring_of(LimitKind::FiveHour),
        week: ring_of(LimitKind::SevenDay),
        fuller: most_spent(limits).map(|window| limit_ring(window, now)),
    };

    IslandSnapshot {
        collapsed,
        live_tokens_per_second,
        combined,
        rows,
        hidden_rows,
        bars,
        model_bars,
        rings,
        today_usd,
        week_usd,
        month_usd: None,
        today_models: sorted_shares(today_by_model),
        today_agents: sorted_shares(today_by_agent),
        week_models: sorted_shares(week_by_model),
        week_agents: sorted_shares(week_by_agent),
        month_models: Vec::new(),
        month_agents: Vec::new(),
        unpriced_models,
        models_seen,
        reported_models,
    }
}

fn limit_bar(window: &LimitWindow, now: DateTime<Utc>) -> LimitBar {
    let computed = pace(window, now);
    LimitBar {
        kind: window.kind.clone(),
        remaining_percent: computed.remaining_percent,
        time_left_percent: computed.time_left_percent,
        verdict: computed.verdict,
        resets_at: window.resets_at,
    }
}

fn limit_ring(window: &LimitWindow, now: DateTime<Utc>) -> LimitRing {
    LimitRing {
        kind: window.kind.clone(),
        used_percent: window.used_percent,
        time_left_percent: pace(window, now).time_left_percent,
    }
}

impl IslandSnapshot {
    pub fn usage_window_bars(&self) -> Vec<LimitBar> {
        self.bars.iter().chain(&self.model_bars).cloned().collect()
    }
}

fn add_model_shares(
    totals: &mut BTreeMap<String, (f64, u64)>,
    prices: &PriceTable,
    shares: &[(String, f64)],
) {
    for (model, usd) in shares {
        let entry = totals.entry(short_model(prices, model)).or_default();
        entry.0 += usd;
    }
}

fn add_model_tokens(
    totals: &mut BTreeMap<String, (f64, u64)>,
    prices: &PriceTable,
    shares: &[(String, u64)],
) {
    for (model, tokens) in shares {
        let entry = totals.entry(short_model(prices, model)).or_default();
        entry.1 += tokens;
    }
}

fn add_agent_share(
    totals: &mut BTreeMap<&'static str, (f64, u64)>,
    agent: &'static str,
    usd: f64,
    tokens: u64,
) {
    let entry = totals.entry(agent).or_default();
    entry.0 += usd;
    entry.1 += tokens;
}

fn sorted_shares<K>(totals: BTreeMap<K, (f64, u64)>) -> Vec<Share>
where
    K: Ord + AsRef<str>,
{
    let mut shares: Vec<Share> = totals
        .into_iter()
        .filter(|(_label, (usd, tokens))| *usd > 0.0 || *tokens > 0)
        .map(|(label, (usd, tokens))| Share {
            label: label.as_ref().to_string(),
            usd,
            tokens,
        })
        .collect();
    shares.sort_by(|a, b| b.usd.total_cmp(&a.usd).then_with(|| a.label.cmp(&b.label)));
    shares
}

#[derive(Clone, Copy, Debug)]
pub struct Memory {
    pub since: DateTime<Utc>,
    pub whole: bool,
}

#[cfg(test)]
thread_local! {
    static SUMMARIZE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub fn fill_month<'a, Tz: TimeZone>(
    snapshot: &mut IslandSnapshot,
    sessions: impl Iterator<Item = &'a Session>,
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    now: DateTime<Utc>,
    tz: &Tz,
) {
    let today = now.with_timezone(tz).date_naive();
    let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
    let sessions: Vec<&Session> = sessions.collect();
    let mut total = 0.0;
    let mut models: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut agents: BTreeMap<String, (f64, u64)> = BTreeMap::new();
    let mut incomplete = false;
    for offset in 0..LEDGER_MONTH_DAYS {
        let date = add_days(window_start, offset);
        let Some(rows) = day_rows(&sessions, ledger, prices, memory, date, today, tz) else {
            incomplete = true;
            break;
        };
        for row in &rows {
            let usd = row_cost(prices, row);
            let tokens = row.tokens.work_tokens();
            total += usd;
            let model = models.entry(short_model(prices, &row.model)).or_default();
            model.0 += usd;
            model.1 += tokens;
            let agent = agents
                .entry(provider_label(row.provider).to_string())
                .or_default();
            agent.0 += usd;
            agent.1 += tokens;
        }
    }
    if incomplete {
        snapshot.month_usd = None;
        snapshot.month_models.clear();
        snapshot.month_agents.clear();
        return;
    }
    snapshot.month_usd = Some(total);
    snapshot.month_models = sorted_shares(models);
    snapshot.month_agents = sorted_shares(agents);
}

pub(crate) fn day_rows<Tz: TimeZone>(
    sessions: &[&Session],
    ledger: &Ledger,
    prices: &PriceTable,
    memory: Memory,
    date: NaiveDate,
    today: NaiveDate,
    tz: &Tz,
) -> Option<Vec<LedgerRow>> {
    let (start, end) = day_bounds(date, tz);
    if let Some(day) = ledger.stored_day(date, tz) {
        return Some(day.rows.clone());
    }
    #[cfg(test)]
    SUMMARIZE_CALLS.with(|calls| calls.set(calls.get() + 1));
    if date < today && (start < memory.since || !memory.whole) {
        return None;
    }
    Some(summarize_day(sessions.iter().copied(), prices, start, end).rows)
}

fn provider_label(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "Claude",
        Provider::OpenCode => "OpenCode",
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LedgerSyncPlan {
    pub memory_forget: DateTime<Utc>,
    pub ledger_prune_before: NaiveDate,
    pub capture_dates: Vec<NaiveDate>,
    pub backfill_dates: Vec<NaiveDate>,
}

pub fn ledger_sync_plan<Tz: TimeZone>(
    now: DateTime<Utc>,
    tz: &Tz,
    ledger: &Ledger,
    memory_since: DateTime<Utc>,
    week_start: DateTime<Utc>,
    running_turns: &[DateTime<Utc>],
    memory_whole: bool,
) -> LedgerSyncPlan {
    let today = now.with_timezone(tz).date_naive();
    let window_start = add_days(today, -(LEDGER_MONTH_DAYS - 1));
    let mut capture_dates = Vec::new();
    let mut backfill_dates = Vec::new();
    let mut first_open = None;
    for date in ledger.missing(window_start, today, tz) {
        let (start, end) = day_bounds(date, tz);
        if end.timestamp() + LEDGER_GRACE_SECONDS > now.timestamp() {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else if start < memory_since {
            backfill_dates.push(date);
        } else if !memory_whole || running_turns.iter().any(|started| *started < end) {
            if first_open.is_none() {
                first_open = Some(date);
            }
        } else {
            capture_dates.push(date);
        }
    }
    LedgerSyncPlan {
        memory_forget: match first_open {
            Some(date) => day_bounds(date, tz).0.min(week_start),
            None => week_start,
        },
        ledger_prune_before: add_days(today, -LEDGER_RETENTION_DAYS),
        capture_dates,
        backfill_dates,
    }
}

pub const LEDGER_GRACE_SECONDS: i64 = 30 * 60;

pub const LEDGER_MONTH_DAYS: i64 = 30;
const LEDGER_RETENTION_DAYS: i64 = 35;

pub fn week_start<Tz: TimeZone>(now: DateTime<Utc>, tz: &Tz) -> DateTime<Utc> {
    let today = now.with_timezone(tz).date_naive();
    let days_from_monday = i64::from(today.weekday().num_days_from_monday());
    day_bounds(add_days(today, -days_from_monday), tz).0
}

pub(crate) fn add_days(date: NaiveDate, days: i64) -> NaiveDate {
    date.checked_add_signed(TimeDelta::days(days))
        .expect("date stays inside the chrono range")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::record::{AssistantMessage, ClaudeLine, ClaudeRecord};
    use crate::ledger::{LedgerDay, LedgerRow, summarize_day};
    use crate::opencode::{OpenCodeAnswer, SessionTotals};
    use crate::pricing::{ModelPrice, Speed, TokenUsage};
    use crate::session::{Stream, SubagentMeta};
    use crate::turn::TurnEvent;
    use chrono::FixedOffset;

    const OPUS: &str = "claude-opus-5-5";

    fn utc(instant: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(instant)
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn tz(hours: i32) -> FixedOffset {
        FixedOffset::east_opt(hours * 3600).expect("valid offset")
    }

    fn naive(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("valid date")
    }

    fn prices() -> PriceTable {
        PriceTable::from_json(
            r#"{"models":{"claude-opus-5-5":{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}},"families":{"opus":"claude-opus-5-5"}}"#,
        )
        .expect("valid price table")
    }

    fn within(actual: f64, expected: f64) -> bool {
        (actual - expected).abs() < 1e-9
    }

    fn dollars(millions: u64) -> u64 {
        millions * 1_000_000
    }

    fn usage(input: u64) -> TokenUsage {
        TokenUsage {
            input,
            ..TokenUsage::default()
        }
    }

    fn line(record: ClaudeRecord) -> ClaudeLine {
        ClaudeLine { cwd: None, record }
    }

    fn push(session: &mut Session, records: impl IntoIterator<Item = ClaudeRecord>) {
        for record in records {
            session.apply(&Stream::Main, line(record));
        }
    }

    fn push_subagent(
        session: &mut Session,
        name: &str,
        records: impl IntoIterator<Item = ClaudeRecord>,
    ) {
        let stream = Stream::Subagent(name.to_string());
        for record in records {
            session.apply(&stream, line(record));
        }
    }

    fn assistant(
        at: DateTime<Utc>,
        message_id: &str,
        model: &str,
        closing: bool,
        input: u64,
    ) -> ClaudeRecord {
        ClaudeRecord::Assistant(AssistantMessage {
            at,
            message_id: message_id.to_string(),
            request_id: Some("req_1".to_string()),
            model: model.to_string(),
            stop_reason: closing.then(|| "end_turn".to_string()),
            usage: usage(input),
            speed: Speed::Standard,
        })
    }

    fn finished(id: &str, model: &str, at: DateTime<Utc>, usd: u64) -> Session {
        let mut session = Session::new(Provider::Claude, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: at - TimeDelta::seconds(1),
                },
                assistant(at, "msg_1", model, true, dollars(usd)),
            ],
        );
        session
    }

    fn running(id: &str, model: &str, last: DateTime<Utc>, usd: u64) -> Session {
        let mut session = Session::new(Provider::Claude, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: last - TimeDelta::minutes(2),
                },
                assistant(last, "msg_1", model, false, dollars(usd)),
            ],
        );
        session
    }

    fn titled(mut session: Session, name: &str) -> Session {
        push(&mut session, [ClaudeRecord::Title(name.to_string())]);
        session
    }

    fn five_hour(used_percent: f64, resets_at: &str) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::FiveHour,
            used_percent,
            window_minutes: 300,
            resets_at: utc(resets_at),
        }
    }

    fn seven_day(used_percent: f64, resets_at: &str) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::SevenDay,
            used_percent,
            window_minutes: 10080,
            resets_at: utc(resets_at),
        }
    }

    fn model_window(name: &str, used_percent: f64) -> LimitWindow {
        LimitWindow {
            kind: LimitKind::SevenDayModel(name.to_string()),
            used_percent,
            window_minutes: 10080,
            resets_at: utc("2026-12-06T12:00:00+00:00"),
        }
    }

    fn snapshot(
        sessions: &[Session],
        limits: &[LimitWindow],
        now: &str,
        offset: i32,
    ) -> IslandSnapshot {
        snapshot_with_windows(sessions, limits, now, offset, SpeedWindows::default())
    }

    fn snapshot_with_windows(
        sessions: &[Session],
        limits: &[LimitWindow],
        now: &str,
        offset: i32,
        windows: SpeedWindows,
    ) -> IslandSnapshot {
        build_snapshot(
            sessions,
            &[],
            &prices(),
            limits,
            utc(now),
            &tz(offset),
            windows,
        )
    }

    fn answer_at(at: DateTime<Utc>, message_id: &str, closing: bool, output: u64) -> ClaudeRecord {
        ClaudeRecord::Assistant(AssistantMessage {
            at,
            message_id: message_id.to_string(),
            request_id: Some("req_1".to_string()),
            model: OPUS.to_string(),
            stop_reason: closing.then(|| "end_turn".to_string()),
            usage: TokenUsage {
                output,
                ..TokenUsage::default()
            },
            speed: Speed::Standard,
        })
    }

    fn running_with_output(
        provider: Provider,
        id: &str,
        started: DateTime<Utc>,
        ended: DateTime<Utc>,
        output: u64,
    ) -> Session {
        let mut session = Session::new(provider, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt { at: started },
                answer_at(ended, "msg_1", false, output),
            ],
        );
        session
    }

    #[test]
    fn the_island_speed_divides_the_output_inside_its_window_by_its_window() {
        let now = utc("2026-12-02T12:00:00Z");
        let first = running_with_output(
            Provider::Claude,
            "a",
            now - TimeDelta::seconds(90),
            now - TimeDelta::seconds(30),
            1_200,
        );
        let second = running_with_output(
            Provider::OpenCode,
            "b",
            now - TimeDelta::seconds(80),
            now - TimeDelta::seconds(20),
            600,
        );
        let snapshot = snapshot(&[first, second], &[], "2026-12-02T12:00:00Z", 0);
        assert!(
            within(
                snapshot.live_tokens_per_second.unwrap_or_default(),
                1_000.0 / 60.0
            ),
            "of the 1 200-token answer only its last 30 s and of the 600-token one only its \
             last 40 s lie inside the minute: {:?}",
            snapshot.live_tokens_per_second
        );
    }

    #[test]
    fn the_island_speed_is_out_while_nothing_runs_or_the_minute_counted_nothing() {
        let now = utc("2026-12-02T12:00:00Z");
        let closed = {
            let mut session = Session::new(Provider::Claude, "a".to_string());
            push(
                &mut session,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::seconds(40),
                    },
                    answer_at(now - TimeDelta::seconds(20), "msg_1", true, 1_000),
                ],
            );
            session
        };
        assert_eq!(
            snapshot(&[closed], &[], "2026-12-02T12:00:00Z", 0).live_tokens_per_second,
            None,
            "a closed session must not light the island speed"
        );
        let stale = running_with_output(
            Provider::Claude,
            "b",
            now - TimeDelta::minutes(3),
            now - TimeDelta::minutes(2),
            5_000,
        );
        assert_eq!(
            snapshot(&[stale], &[], "2026-12-02T12:00:00Z", 0).live_tokens_per_second,
            None,
            "the running session's last answer ended over a minute ago"
        );
    }

    #[test]
    fn the_island_window_decides_which_output_counts_and_what_it_is_divided_by() {
        let now = utc("2026-12-02T12:00:00Z");
        let sessions = || {
            [
                running_with_output(
                    Provider::Claude,
                    "older",
                    now - TimeDelta::seconds(80),
                    now - TimeDelta::seconds(20),
                    300,
                ),
                running_with_output(
                    Provider::OpenCode,
                    "recent",
                    now - TimeDelta::seconds(20),
                    now - TimeDelta::seconds(5),
                    150,
                ),
            ]
        };
        let minute = snapshot_with_windows(
            &sessions(),
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::M1,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(
                minute.live_tokens_per_second.unwrap_or_default(),
                350.0 / 60.0
            ),
            "a 60 s window must keep the 40 s of the answer that ended 20 s ago which lie \
             inside it, the whole answer that ended 5 s ago, and divide by 60"
        );
        let quarter = snapshot_with_windows(
            &sessions(),
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::S15,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(
                quarter.live_tokens_per_second.unwrap_or_default(),
                100.0 / 15.0
            ),
            "a 15 s window must keep only the last 10 s of the answer that ended 5 s ago \
             (the one that ended 20 s ago is gone) and divide by 15"
        );
    }

    #[test]
    fn the_five_second_island_window_counts_an_answer_three_seconds_ago_and_not_one_seven_seconds_ago()
     {
        let now = utc("2026-12-02T12:00:00Z");
        let sessions = [
            running_with_output(
                Provider::Claude,
                "fresh",
                now - TimeDelta::seconds(10),
                now - TimeDelta::seconds(3),
                350,
            ),
            running_with_output(
                Provider::OpenCode,
                "gone",
                now - TimeDelta::seconds(90),
                now - TimeDelta::seconds(7),
                150,
            ),
        ];
        let five = snapshot_with_windows(
            &sessions,
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::S5,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(five.live_tokens_per_second.unwrap_or_default(), 20.0),
            "a 5 s window must count the 2 s of the 7 s answer that ended 3 s ago which lie \
             inside it, drop the answer that ended 7 s ago and divide by 5"
        );
    }

    #[test]
    fn the_island_speed_spreads_an_answer_over_its_own_span() {
        let now = utc("2026-12-02T12:00:00Z");
        let writer = running_with_output(
            Provider::Claude,
            "long",
            now - TimeDelta::seconds(62),
            now - TimeDelta::seconds(2),
            9_000,
        );
        let five = snapshot_with_windows(
            &[writer],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::S5,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(five.live_tokens_per_second.unwrap_or_default(), 90.0),
            "9 000 tokens written over 60 s and ending 2 s ago must show the 3 s of its span \
             inside the 5 s window, not 9 000 divided by 5: {:?}",
            five.live_tokens_per_second
        );
    }

    #[test]
    fn an_answer_covering_the_whole_window_shows_its_own_rate() {
        let now = utc("2026-12-02T12:00:00Z");
        let writer = running_with_output(
            Provider::Claude,
            "open",
            now - TimeDelta::seconds(60),
            now,
            9_000,
        );
        let five = snapshot_with_windows(
            &[writer],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::S5,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(five.live_tokens_per_second.unwrap_or_default(), 150.0),
            "9 000 tokens spread over 60 s read as their own 150 t/s, not 9 000 divided by 5: \
             {:?}",
            five.live_tokens_per_second
        );
    }

    #[test]
    fn the_island_throughput_sums_parallel_writers_at_their_own_rates() {
        let now = utc("2026-12-02T12:00:00Z");
        let fast = running_with_output(
            Provider::Claude,
            "fast",
            now - TimeDelta::seconds(30),
            now,
            3_000,
        );
        let slower = running_with_output(
            Provider::OpenCode,
            "slow",
            now - TimeDelta::seconds(30),
            now,
            4_200,
        );
        let five = snapshot_with_windows(
            &[fast, slower],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::S5,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(five.live_tokens_per_second.unwrap_or_default(), 240.0),
            "a window inside both answers must read 100 + 140 = 240 t/s: {:?}",
            five.live_tokens_per_second
        );
    }

    #[test]
    fn the_row_window_decides_whether_an_answer_three_minutes_ago_still_gives_a_row_a_speed() {
        let now = utc("2026-12-02T12:00:00Z");
        let answered = || {
            running_with_output(
                Provider::Claude,
                "slow",
                now - TimeDelta::minutes(4),
                now - TimeDelta::minutes(3),
                2_000,
            )
        };
        let five_minutes = snapshot_with_windows(
            &[answered()],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::M1,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            five_minutes.rows[0].tokens_per_second.is_some(),
            "a 5 m row window must still count the answer that ended 3 minutes ago"
        );
        let two_minutes = snapshot_with_windows(
            &[answered()],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::M1,
                row: SpeedWindow::M2,
            },
        );
        assert_eq!(
            two_minutes.rows[0].tokens_per_second, None,
            "a 2 m row window must forget the answer that ended 3 minutes ago"
        );
    }

    #[test]
    fn a_running_row_reports_its_tokens_per_second_and_an_idle_row_reports_none() {
        let now = utc("2026-12-02T12:00:00Z");
        let live = running_with_output(
            Provider::Claude,
            "live",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(10),
            1_200,
        );
        let idle = {
            let mut session = Session::new(Provider::Claude, "idle".to_string());
            push(
                &mut session,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::seconds(40),
                    },
                    answer_at(now - TimeDelta::seconds(20), "msg_1", true, 1_200),
                ],
            );
            session
        };
        let snapshot = snapshot(&[live, idle], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), 2);
        assert!(snapshot.rows[0].running_since.is_some());
        assert!(within(
            snapshot.rows[0].tokens_per_second.unwrap_or_default(),
            20.0
        ));
        assert_eq!(snapshot.rows[1].tokens_per_second, None);
    }

    #[test]
    fn a_thread_row_aggregates_its_members_and_a_child_row_keeps_its_own_speed() {
        let now = utc("2026-12-02T12:00:00Z");
        let parent = running_with_output(
            Provider::Claude,
            "parent",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(10),
            1_200,
        );
        let child = running_with_output(
            Provider::OpenCode,
            "ses_child",
            now - TimeDelta::seconds(40),
            now - TimeDelta::seconds(10),
            300,
        );
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        let row = &snapshot.rows[0];
        assert!(within(
            row.tokens_per_second.unwrap_or_default(),
            1_500.0 * 1_000.0 / 90_000.0
        ));
        assert_eq!(row.children.len(), 1);
        assert!(within(
            row.children[0].tokens_per_second.unwrap_or_default(),
            10.0
        ));
    }

    #[test]
    fn combined_adds_the_speed_of_each_running_row_and_the_throughput_stays_separate() {
        let now = utc("2026-12-02T12:00:00Z");
        let first = running_with_output(
            Provider::Claude,
            "a",
            now - TimeDelta::seconds(90),
            now - TimeDelta::seconds(30),
            1_200,
        );
        let second = running_with_output(
            Provider::OpenCode,
            "b",
            now - TimeDelta::seconds(165),
            now - TimeDelta::seconds(45),
            600,
        );
        let snapshot = snapshot(&[first, second], &[], "2026-12-02T12:00:00Z", 0);
        assert!(
            within(snapshot.live_tokens_per_second.unwrap_or_default(), 11.25),
            "the minute holds 30 s of the first answer and 15 s of the second: {:?}",
            snapshot.live_tokens_per_second
        );
        assert!(within(snapshot.combined.unwrap_or_default(), 25.0));
    }

    #[test]
    fn combined_counts_sessions_hidden_below_the_eight_rows() {
        let now = utc("2026-12-02T12:00:00Z");
        let sessions: Vec<Session> = (0..10)
            .map(|n| {
                running_with_output(
                    Provider::Claude,
                    &format!("s{n}"),
                    now - TimeDelta::seconds(70),
                    now - TimeDelta::seconds(10),
                    600,
                )
            })
            .collect();
        let snapshot = snapshot(&sessions, &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
        assert_eq!(snapshot.hidden_rows, 2);
        assert!(
            within(snapshot.combined.unwrap_or_default(), 100.0),
            "ten running sessions at 10 t/s each must add to 100: {:?}",
            snapshot.combined
        );
    }

    #[test]
    fn combined_counts_each_thread_member_once_by_its_own_speed() {
        let now = utc("2026-12-02T12:00:00Z");
        let parent = running_with_output(
            Provider::Claude,
            "parent",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(10),
            1_200,
        );
        let child = running_with_output(
            Provider::OpenCode,
            "ses_child",
            now - TimeDelta::seconds(40),
            now - TimeDelta::seconds(10),
            300,
        );
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows[0].children.len(), 1);
        assert!(
            within(snapshot.combined.unwrap_or_default(), 30.0),
            "the parent's own 20 t/s and the child's own 10 t/s must both count once: {:?}",
            snapshot.combined
        );
    }

    #[test]
    fn combined_adds_the_own_speeds_of_a_thread_parent_and_its_two_running_children() {
        let now = utc("2026-12-02T12:00:00Z");
        let parent = running_with_output(
            Provider::Claude,
            "parent",
            now - TimeDelta::seconds(90),
            now - TimeDelta::seconds(30),
            1_200,
        );
        let first = running_with_output(
            Provider::OpenCode,
            "ses_a",
            now - TimeDelta::seconds(100),
            now - TimeDelta::seconds(40),
            600,
        );
        let second = running_with_output(
            Provider::OpenCode,
            "ses_b",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(40),
            300,
        );
        let links = [
            link((Provider::OpenCode, "ses_a"), (Provider::Claude, "parent")),
            link((Provider::OpenCode, "ses_b"), (Provider::Claude, "parent")),
        ];
        let snapshot = linked(&[parent, first, second], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].children.len(), 2);
        assert!(
            within(snapshot.combined.unwrap_or_default(), 40.0),
            "20 t/s of the parent, 10 t/s of each child must add to 40: {:?}",
            snapshot.combined
        );
    }

    #[test]
    fn combined_ignores_an_idle_root_and_counts_only_the_running_child() {
        let now = utc("2026-12-02T12:00:00Z");
        let root = {
            let mut session = Session::new(Provider::Claude, "parent".to_string());
            push(
                &mut session,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::minutes(2),
                    },
                    answer_at(now - TimeDelta::minutes(1), "msg_1", true, 1_200),
                ],
            );
            session
        };
        let child = running_with_output(
            Provider::OpenCode,
            "ses_child",
            now - TimeDelta::seconds(40),
            now - TimeDelta::seconds(10),
            300,
        );
        let snapshot = linked(&[root, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert!(
            within(snapshot.combined.unwrap_or_default(), 10.0),
            "only the running child's own 10 t/s counts: {:?}",
            snapshot.combined
        );
    }

    #[test]
    fn an_empty_island_window_falls_back_to_the_run_speed_and_a_wider_one_counts_the_answer() {
        let now = utc("2026-12-02T12:00:00Z");
        let answered = || {
            running_with_output(
                Provider::Claude,
                "slow",
                now - TimeDelta::seconds(239),
                now - TimeDelta::seconds(119),
                2_400,
            )
        };
        let faded = snapshot_with_windows(
            &[answered()],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::M1,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(faded.rows[0].tokens_per_second.unwrap_or_default(), 20.0),
            "the 5 m row window must still show the answer that ended just under 2 minutes ago"
        );
        assert!(
            within(faded.combined.unwrap_or_default(), 20.0),
            "the 60 s island window holds no answer, so the running agent counts with its speed since it started: {:?}",
            faded.combined
        );
        let counted = snapshot_with_windows(
            &[answered()],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::M2,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(counted.combined.unwrap_or_default(), 20.0),
            "the 2 m island window must still count the answer overlapping its first second: {:?}",
            counted.combined
        );
    }

    #[test]
    fn combined_is_out_when_no_row_has_a_speed_although_the_throughput_counted_the_tokens() {
        let now = utc("2026-12-02T12:00:00Z");
        let short_answers = running_with_output(
            Provider::Claude,
            "a",
            now - TimeDelta::seconds(40),
            now - TimeDelta::seconds(10),
            50,
        );
        let running = snapshot(&[short_answers], &[], "2026-12-02T12:00:00Z", 0);
        assert!(running.live_tokens_per_second.is_some());
        assert_eq!(running.combined, None);
        let closed = {
            let mut session = Session::new(Provider::Claude, "closed".to_string());
            push(
                &mut session,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::seconds(40),
                    },
                    answer_at(now - TimeDelta::seconds(20), "msg_1", true, 1_000),
                ],
            );
            session
        };
        let closed_snapshot = snapshot(&[closed], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(
            closed_snapshot.combined, None,
            "an idle row must not feed the combined sum"
        );
    }

    #[test]
    fn nothing_at_all_gives_an_empty_idle_snapshot() {
        let snapshot = snapshot(&[], &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        assert!(snapshot.rows.is_empty());
        assert_eq!(snapshot.hidden_rows, 0);
        assert!(snapshot.bars.is_empty());
        assert_eq!(snapshot.rings, LimitRings::default());
        assert!(within(snapshot.today_usd, 0.0));
        assert!(within(snapshot.week_usd, 0.0));
        assert!(snapshot.unpriced_models.is_empty());
        assert!(snapshot.models_seen.is_empty());
    }

    #[test]
    fn running_sessions_collapse_into_providers_dollars_and_count() {
        let first = running("run_a", OPUS, utc("2026-12-02T11:58:00Z"), 4);
        let second = running("run_b", OPUS, utc("2026-12-02T11:57:00Z"), 8);
        let done = finished("done_c", OPUS, utc("2026-12-02T11:50:00Z"), 1);
        let snapshot = snapshot(&[first, second, done], &[], "2026-12-02T12:00:00Z", 0);
        match &snapshot.collapsed {
            Collapsed::Running {
                providers,
                total_usd,
                count,
            } => {
                assert_eq!(providers, &vec![Provider::Claude]);
                assert!(within(*total_usd, 12.0), "{total_usd:?}");
                assert_eq!(*count, 2);
            }
            other => panic!("expected a running collapse, got {other:?}"),
        }
        assert_eq!(snapshot.rows.len(), 3);
        assert_eq!(snapshot.rows[0].name, "run_a");
        assert_eq!(snapshot.rows[0].model, "opus");
        assert_eq!(
            snapshot.rows[0].running_since,
            Some(utc("2026-12-02T11:56:00Z"))
        );
        assert!(within(snapshot.rows[0].cost_usd, 4.0));
        assert_eq!(snapshot.rows[1].name, "run_b");
        assert_eq!(snapshot.rows[2].name, "done_c");
        assert_eq!(snapshot.rows[2].running_since, None);
        assert!(within(snapshot.rows[2].cost_usd, 1.0));
    }

    #[test]
    fn totals_split_at_local_midnight_within_the_week() {
        let mut mixed = Session::new(Provider::Claude, "mix".to_string());
        push(
            &mut mixed,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T08:59:00Z"),
                },
                assistant(
                    utc("2026-12-01T09:00:00Z"),
                    "msg_1",
                    OPUS,
                    false,
                    dollars(5),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T08:59:00Z"),
                },
                assistant(utc("2026-12-02T09:00:00Z"), "msg_2", OPUS, true, dollars(3)),
            ],
        );
        let snapshot = snapshot(&[mixed], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 3.0 });
        assert!(within(snapshot.today_usd, 3.0));
        assert!(within(snapshot.week_usd, 8.0));
        assert_eq!(snapshot.rows.len(), 1);
        assert!(within(snapshot.rows[0].cost_usd, 8.0));
    }

    #[test]
    fn a_hidden_session_adds_money_without_a_row_and_without_running_state() {
        let visible = finished("visible", OPUS, utc("2026-12-02T11:00:00Z"), 1);
        let mut secret = running("title", OPUS, utc("2026-12-02T11:58:00Z"), 4);
        push_subagent(
            &mut secret,
            "a",
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T11:56:00Z"),
                },
                assistant(
                    utc("2026-12-02T11:57:00Z"),
                    "msg_sub",
                    OPUS,
                    false,
                    dollars(2),
                ),
            ],
        );
        secret.set_hidden();
        let snapshot = snapshot(&[visible, secret], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 7.0 });
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].id, "visible");
        assert!(snapshot.rows[0].children.is_empty());
        assert!(within(snapshot.today_usd, 7.0), "{}", snapshot.today_usd);
        assert!(within(snapshot.week_usd, 7.0), "{}", snapshot.week_usd);
        assert_eq!(snapshot.live_tokens_per_second, None);
        assert_eq!(snapshot.combined, None);
        let agents: Vec<(&str, f64)> = snapshot
            .today_agents
            .iter()
            .map(|share| (share.label.as_str(), share.usd))
            .collect();
        assert_eq!(agents, [("Claude", 7.0)]);
        let models: Vec<(&str, f64)> = snapshot
            .today_models
            .iter()
            .map(|share| (share.label.as_str(), share.usd))
            .collect();
        assert_eq!(models, [("opus", 7.0)]);
    }

    #[test]
    fn the_throughput_and_combined_ignore_hidden_sessions() {
        let now = utc("2026-12-02T12:00:00Z");
        let visible = running_with_output(
            Provider::Claude,
            "visible",
            now - TimeDelta::seconds(20),
            now - TimeDelta::seconds(10),
            500,
        );
        let mut secret = running_with_output(
            Provider::Claude,
            "title",
            now - TimeDelta::seconds(20),
            now - TimeDelta::seconds(5),
            1_500,
        );
        secret.set_hidden();
        let snapshot = snapshot_with_windows(
            &[visible, secret],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            SpeedWindows {
                island: SpeedWindow::M1,
                row: SpeedWindow::M5,
            },
        );
        assert!(
            within(
                snapshot.live_tokens_per_second.unwrap_or_default(),
                500.0 / 60.0
            ),
            "the hidden session's 1 500 tokens must stay out of the throughput: {:?}",
            snapshot.live_tokens_per_second
        );
        assert!(
            within(snapshot.combined.unwrap_or_default(), 50.0),
            "only the visible agent's 500 tokens in 10 s may feed the combined speed: {:?}",
            snapshot.combined
        );
    }

    #[test]
    fn the_running_session_with_the_latest_activity_comes_first() {
        let late = running("late", OPUS, utc("2026-11-30T10:07:00Z"), 1);
        let early = running("early", OPUS, utc("2026-11-30T10:05:00Z"), 1);
        let snapshot = snapshot(&[early, late], &[], "2026-11-30T10:08:00Z", 0);
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(snapshot.rows[0].name, "late");
        assert_eq!(
            snapshot.rows[0].last_activity,
            Some(utc("2026-11-30T10:07:00Z"))
        );
    }

    #[test]
    fn a_running_session_from_yesterday_is_still_a_row() {
        let night = running("night", OPUS, utc("2026-12-01T23:58:00Z"), 2);
        let snapshot = snapshot(&[night], &[], "2026-12-02T00:03:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "night");
        match &snapshot.collapsed {
            Collapsed::Running {
                count, total_usd, ..
            } => {
                assert_eq!(*count, 1);
                assert!(within(*total_usd, 2.0), "{total_usd:?}");
            }
            other => panic!("expected a running collapse, got {other:?}"),
        }
    }

    #[test]
    fn a_running_subagent_makes_an_idle_session_show_as_running() {
        let mut quiet = finished("quiet", OPUS, utc("2026-12-02T11:50:00Z"), 1);
        push_subagent(
            &mut quiet,
            "a",
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T11:56:00Z"),
                },
                assistant(utc("2026-12-02T11:57:00Z"), "msg_sub", OPUS, false, 0),
            ],
        );
        let snapshot = snapshot(&[quiet], &[], "2026-12-02T11:59:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(
            snapshot.rows[0].running_since,
            Some(utc("2026-12-02T11:56:00Z"))
        );
        match &snapshot.collapsed {
            Collapsed::Running { count, .. } => assert_eq!(*count, 1),
            other => panic!("expected a running collapse, got {other:?}"),
        }
    }

    fn sub_meta(description: Option<&str>, model: Option<&str>, finished: bool) -> SubagentMeta {
        SubagentMeta {
            description: description.map(str::to_string),
            model: model.map(str::to_string),
            finished,
        }
    }

    fn running_subagent(
        session: &mut Session,
        agent: &str,
        started: DateTime<Utc>,
        ended: DateTime<Utc>,
        output: u64,
    ) {
        push_subagent(
            session,
            agent,
            [
                ClaudeRecord::Prompt { at: started },
                answer_at(ended, "msg_sub", false, output),
            ],
        );
    }

    #[test]
    fn a_running_claude_subagent_shows_as_a_named_sub_row() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        running_subagent(
            &mut parent,
            "agent-a1",
            now - TimeDelta::seconds(60),
            now - TimeDelta::seconds(30),
            600,
        );
        parent.set_subagent_meta(
            "agent-a1",
            sub_meta(Some("44 Usage window UX fixes"), None, false),
        );
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert_eq!(children[0].id, "parent/agent-a1");
        assert_eq!(children[0].name, "44 Usage window UX fixes");
        assert_eq!(children[0].provider, Provider::Claude);
        assert_eq!(children[0].model, "opus");
        assert_eq!(
            children[0].running_since,
            Some(now - TimeDelta::seconds(60))
        );
        assert_eq!(
            children[0].last_activity,
            Some(now - TimeDelta::seconds(30))
        );
        assert!(within(
            children[0].tokens_per_second.unwrap_or_default(),
            20.0
        ));
        assert!(children[0].children.is_empty());
    }

    #[test]
    fn a_subagent_without_meta_is_named_subagent() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        running_subagent(
            &mut parent,
            "agent-a1",
            now - TimeDelta::seconds(60),
            now - TimeDelta::seconds(30),
            600,
        );
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert_eq!(children[0].name, "subagent");
        assert_eq!(children[0].model, "opus");
    }

    #[test]
    fn a_subagent_with_only_a_prompt_takes_its_model_from_meta() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        push_subagent(
            &mut parent,
            "agent-a1",
            [ClaudeRecord::Prompt {
                at: now - TimeDelta::minutes(2),
            }],
        );
        parent.set_subagent_meta(
            "agent-a1",
            sub_meta(None, Some("qwen3.8-flash-next"), false),
        );
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert_eq!(children[0].name, "subagent");
        assert_eq!(children[0].model, "qwen3.8-flash-next");
        assert_eq!(children[0].tokens_per_second, None);
        assert_eq!(children[0].last_activity, Some(now - TimeDelta::minutes(2)));
    }

    #[test]
    fn a_subagent_row_disappears_when_meta_marks_it_finished() {
        let now = utc("2026-12-02T12:00:00Z");
        let worker = |finished_flag: bool| {
            let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
            running_subagent(
                &mut parent,
                "agent-a1",
                now - TimeDelta::seconds(60),
                now - TimeDelta::seconds(30),
                600,
            );
            parent.set_subagent_meta("agent-a1", sub_meta(Some("worker"), None, finished_flag));
            parent
        };
        let before = snapshot(&[worker(false)], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(before.rows[0].children.len(), 1);
        assert!(before.rows[0].running_since.is_some());
        let after = snapshot(&[worker(true)], &[], "2026-12-02T12:00:00Z", 0);
        assert!(after.rows[0].children.is_empty(), "{:?}", after.rows[0]);
        assert!(after.rows[0].running_since.is_some());
    }

    #[test]
    fn the_parent_row_cost_still_includes_its_subagent_money() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        push_subagent(
            &mut parent,
            "agent-a1",
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::minutes(2),
                },
                assistant(
                    utc("2026-12-02T11:59:00Z"),
                    "msg_sub",
                    OPUS,
                    false,
                    dollars(3),
                ),
            ],
        );
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        assert!(
            within(snapshot.rows[0].cost_usd, 5.0),
            "{:?}",
            snapshot.rows[0].cost_usd
        );
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert!(
            within(children[0].cost_usd, 3.0),
            "{:?}",
            children[0].cost_usd
        );
    }

    #[test]
    fn combined_adds_the_subagents_own_speed_and_the_parents_speed_from_its_main_stream() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = running_with_output(
            Provider::Claude,
            "parent",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(10),
            1_200,
        );
        push_subagent(
            &mut parent,
            "agent-a1",
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::seconds(50),
                },
                answer_at(now - TimeDelta::seconds(20), "msg_sub", false, 300),
            ],
        );
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        assert!(
            within(snapshot.combined.unwrap_or_default(), 30.0),
            "the main stream's own 20 t/s and the subagent stream's own 10 t/s must both count: {:?}",
            snapshot.combined
        );
        assert!(within(
            snapshot.rows[0].tokens_per_second.unwrap_or_default(),
            1_500.0 * 1_000.0 / 90_000.0
        ));
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1);
        assert!(within(
            children[0].tokens_per_second.unwrap_or_default(),
            10.0
        ));
    }

    #[test]
    fn combined_keeps_each_running_agents_run_speed_when_its_last_answer_left_the_window() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = running_with_output(
            Provider::Claude,
            "parent",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(10),
            1_200,
        );
        push_subagent(
            &mut parent,
            "agent-a1",
            [
                ClaudeRecord::Prompt {
                    at: now - TimeDelta::seconds(50),
                },
                answer_at(now - TimeDelta::seconds(20), "msg_sub", false, 300),
            ],
        );
        let windows = SpeedWindows {
            island: SpeedWindow::S5,
            row: SpeedWindow::M5,
        };
        let snapshot = snapshot_with_windows(&[parent], &[], "2026-12-02T12:00:00Z", 0, windows);
        assert!(
            within(snapshot.combined.unwrap_or_default(), 30.0),
            "both agents still run and answered inside the 5 m row window, so their own 20 \
             and 10 t/s since they started must add up: {:?}",
            snapshot.combined
        );
    }

    #[test]
    fn combined_drops_the_run_speed_of_an_agent_idle_past_the_row_window() {
        let now = utc("2026-12-02T12:00:00Z");
        let waiter = |idle: TimeDelta| {
            running_with_output(
                Provider::Claude,
                "waiter",
                now - idle - TimeDelta::seconds(60),
                now - idle,
                3_000,
            )
        };
        let windows = SpeedWindows {
            island: SpeedWindow::M1,
            row: SpeedWindow::M5,
        };
        let waiting = snapshot_with_windows(
            &[waiter(TimeDelta::seconds(90))],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            windows,
        );
        assert!(
            within(waiting.combined.unwrap_or_default(), 50.0),
            "an agent waiting on a tool keeps its 3 000 tokens over 60 s as 50 t/s while it \
             is inside the row window: {:?}",
            waiting.combined
        );
        let idle = snapshot_with_windows(
            &[waiter(TimeDelta::minutes(9))],
            &[],
            "2026-12-02T12:00:00Z",
            0,
            windows,
        );
        assert_eq!(idle.rows[0].tokens_per_second, None);
        assert_eq!(
            idle.combined, None,
            "nine minutes without an answer is past the row window, the row shows no speed \
             and Combined must not show one either: {:?}",
            idle.combined
        );
    }

    #[test]
    fn a_child_with_a_closed_turn_counts_only_its_running_subagent() {
        let now = utc("2026-12-02T12:00:00Z");
        let child_with_subagent = || {
            let mut child = finished("child", OPUS, now - TimeDelta::minutes(5), 1);
            running_subagent(
                &mut child,
                "agent-bg",
                now - TimeDelta::seconds(60),
                now - TimeDelta::seconds(30),
                600,
            );
            child
        };
        let parent = titled(
            finished("parent", OPUS, now - TimeDelta::minutes(15), 2),
            "thread",
        );
        let links = [link(
            (Provider::Claude, "child"),
            (Provider::Claude, "parent"),
        )];
        let thread = linked(
            &[parent, child_with_subagent()],
            &links,
            "2026-12-02T12:00:00Z",
        );
        assert_eq!(thread.rows.len(), 1);
        assert_eq!(thread.rows[0].children.len(), 2);
        let (_, _, count) = running_collapse(&thread);
        assert_eq!(
            count, 1,
            "the child's own turn is closed, only its background subagent works"
        );
        assert!(
            within(thread.combined.unwrap_or_default(), 20.0),
            "Combined counts the one working agent: {:?}",
            thread.combined
        );
        let alone = snapshot(&[child_with_subagent()], &[], "2026-12-02T12:00:00Z", 0);
        let (_, _, count) = running_collapse(&alone);
        assert_eq!(
            count, 1,
            "the same session as a root must count the same one agent"
        );
    }

    #[test]
    fn a_thread_counts_its_busy_opencode_sub_sessions_beside_the_main_turn() {
        let now = utc("2026-12-02T12:00:00Z");
        let main = |closing: bool| {
            let mut session = Session::new(Provider::OpenCode, "ses_main".to_string());
            push(
                &mut session,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::minutes(2),
                    },
                    answer_at(now - TimeDelta::seconds(10), "msg_1", closing, 1_200),
                ],
            );
            session.apply_side_turn("ses_c1", TurnEvent::Open(now - TimeDelta::seconds(40)));
            session.apply_side_turn("ses_c2", TurnEvent::Open(now - TimeDelta::seconds(30)));
            session
        };
        let working = snapshot(&[main(false)], &[], "2026-12-02T12:00:00Z", 0);
        let (_, _, count) = running_collapse(&working);
        assert_eq!(
            count, 3,
            "the main turn plus its two busy sub-sessions are three agents"
        );
        let resting = snapshot(&[main(true)], &[], "2026-12-02T12:00:00Z", 0);
        let (_, _, count) = running_collapse(&resting);
        assert_eq!(
            count, 2,
            "with the main turn closed only the two busy sub-sessions work"
        );
    }

    #[test]
    fn busy_opencode_sub_sessions_show_as_child_rows_matching_the_count() {
        let now = utc("2026-12-02T12:00:00Z");
        let main = |closing: bool| {
            let mut session = Session::new(Provider::OpenCode, "ses_main".to_string());
            push(
                &mut session,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::minutes(2),
                    },
                    answer_at(now - TimeDelta::seconds(10), "msg_1", closing, 1_200),
                ],
            );
            session.apply_side_turn("ses_c1", TurnEvent::Open(now - TimeDelta::seconds(40)));
            session.apply_side_turn("ses_c2", TurnEvent::Open(now - TimeDelta::seconds(30)));
            session.set_child_title("ses_c1", "explore the parser");
            session.set_child_totals(
                "ses_c1",
                Some(SessionTotals {
                    model: Some("gateway/qwen3.8-flash-next".to_string()),
                    reported_cost: 0.25,
                }),
            );
            session
        };
        let working = snapshot(&[main(false)], &[], "2026-12-02T12:00:00Z", 0);
        let (_, _, count) = running_collapse(&working);
        let children = &working.rows[0].children;
        assert_eq!(children.len() + 1, count, "{children:?}");
        assert_eq!(children[0].id, "ses_main/ses_c1");
        assert_eq!(children[0].name, "explore the parser");
        assert_eq!(children[0].model, "qwen3.8-flash-next");
        assert!(within(children[0].cost_usd, 0.25));
        assert_eq!(children[1].name, "sub-session");
        assert_eq!(
            children[1].running_since,
            Some(now - TimeDelta::seconds(30))
        );

        let resting = snapshot(&[main(true)], &[], "2026-12-02T12:00:00Z", 0);
        let (_, _, count) = running_collapse(&resting);
        assert_eq!(resting.rows[0].children.len(), count);
    }

    #[test]
    fn a_thread_whose_only_worker_is_a_subagent_marked_finished_still_counts_one() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = finished("parent", OPUS, now - TimeDelta::minutes(10), 2);
        running_subagent(
            &mut parent,
            "agent-a1",
            now - TimeDelta::seconds(60),
            now - TimeDelta::seconds(30),
            600,
        );
        parent.set_subagent_meta("agent-a1", sub_meta(Some("worker"), None, true));
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        assert!(
            snapshot.rows[0].children.is_empty(),
            "{:?}",
            snapshot.rows[0]
        );
        let (_, _, count) = running_collapse(&snapshot);
        assert_eq!(
            count, 1,
            "the thread still shows as running, so at least one agent works in it"
        );
    }

    #[test]
    fn the_running_count_adds_the_main_session_and_its_running_subagents() {
        let now = utc("2026-12-02T12:00:00Z");
        let mut parent = running_with_output(
            Provider::Claude,
            "parent",
            now - TimeDelta::seconds(70),
            now - TimeDelta::seconds(10),
            1_200,
        );
        for agent in ["agent-a1", "agent-a2"] {
            push_subagent(
                &mut parent,
                agent,
                [
                    ClaudeRecord::Prompt {
                        at: now - TimeDelta::seconds(50),
                    },
                    answer_at(now - TimeDelta::seconds(20), agent, false, 300),
                ],
            );
        }
        let snapshot = snapshot(&[parent], &[], "2026-12-02T12:00:00Z", 0);
        let (_, _, count) = running_collapse(&snapshot);
        assert_eq!(
            count, 3,
            "one main session and two running subagents are three agents"
        );
    }

    #[test]
    fn sub_rows_and_t3_children_are_ordered_together_by_their_start() {
        let mut parent = titled(
            finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
            "thread",
        );
        push_subagent(
            &mut parent,
            "agent-early",
            [ClaudeRecord::Prompt {
                at: utc("2026-12-02T11:51:00Z"),
            }],
        );
        push_subagent(
            &mut parent,
            "agent-late",
            [ClaudeRecord::Prompt {
                at: utc("2026-12-02T11:55:00Z"),
            }],
        );
        parent.set_subagent_meta("agent-early", sub_meta(Some("s-early"), None, false));
        parent.set_subagent_meta("agent-late", sub_meta(Some("s-late"), None, false));
        let middle = titled(
            opencode_running("ses_t1", utc("2026-12-02T11:55:00Z"), 1),
            "t-late",
        );
        let last = titled(
            opencode_running("ses_t2", utc("2026-12-02T11:59:00Z"), 1),
            "t-last",
        );
        let links = [
            link((Provider::OpenCode, "ses_t1"), (Provider::Claude, "parent")),
            link((Provider::OpenCode, "ses_t2"), (Provider::Claude, "parent")),
        ];
        let snapshot = linked(&[parent, middle, last], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        let children = &snapshot.rows[0].children;
        let names: Vec<&str> = children.iter().map(|child| child.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "s-early".to_string(),
                "t-late".to_string(),
                "s-late".to_string(),
                "t-last".to_string()
            ]
        );
        assert_eq!(children[0].id, "parent/agent-early");
        assert_eq!(children[1].id, "ses_t1");
        assert_eq!(children[2].id, "parent/agent-late");
        assert_eq!(children[3].id, "ses_t2");
    }

    #[test]
    fn ten_today_sessions_keep_eight_rows_and_hide_two() {
        let sessions: Vec<Session> = (0..10)
            .map(|n| {
                finished(
                    &format!("s{n}"),
                    OPUS,
                    utc(&format!("2026-11-30T10:0{n}:00Z")),
                    1,
                )
            })
            .collect();
        let snapshot = snapshot(&sessions, &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
        assert_eq!(snapshot.hidden_rows, 2);
    }

    #[test]
    fn eight_today_sessions_hide_nothing() {
        let sessions: Vec<Session> = (0..8)
            .map(|n| {
                finished(
                    &format!("s{n}"),
                    OPUS,
                    utc(&format!("2026-11-30T10:0{n}:00Z")),
                    1,
                )
            })
            .collect();
        let snapshot = snapshot(&sessions, &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
        assert_eq!(snapshot.hidden_rows, 0);
    }

    #[test]
    fn equal_activity_breaks_ties_by_name() {
        let at = utc("2026-11-30T10:00:00Z");
        let b = titled(finished("bb", OPUS, at, 1), "b");
        let a = titled(finished("aa", OPUS, at, 1), "a");
        let snapshot = snapshot(&[b, a], &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(snapshot.rows[0].name, "a");
        assert_eq!(snapshot.rows[1].name, "b");
    }

    #[test]
    fn a_session_without_model_shows_an_empty_model() {
        let mut silent = Session::new(Provider::Claude, "silent".to_string());
        push(
            &mut silent,
            [ClaudeRecord::Prompt {
                at: utc("2026-11-30T10:00:00Z"),
            }],
        );
        let snapshot = snapshot(&[silent], &[], "2026-11-30T10:05:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].model, "");
    }

    #[test]
    fn bars_follow_five_hour_then_seven_day_whatever_the_input_order() {
        let five = five_hour(50.0, "2026-11-30T14:30:00Z");
        let seven = seven_day(20.0, "2026-12-04T00:00:00Z");
        let snapshot = snapshot(&[], &[seven, five], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 2);
        assert_eq!(
            snapshot.bars[0],
            LimitBar {
                kind: LimitKind::FiveHour,
                remaining_percent: 50.0,
                time_left_percent: 50.0,
                verdict: PaceVerdict::OnTrack,
                resets_at: utc("2026-11-30T14:30:00Z"),
            }
        );
        assert_eq!(
            snapshot.bars[1],
            LimitBar {
                kind: LimitKind::SevenDay,
                remaining_percent: 80.0,
                time_left_percent: 50.0,
                verdict: PaceVerdict::Under,
                resets_at: utc("2026-12-04T00:00:00Z"),
            }
        );
    }

    #[test]
    fn a_missing_window_is_skipped_in_bars() {
        let five = five_hour(50.0, "2026-11-30T14:30:00Z");
        let snapshot = snapshot(&[], &[five], "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 1);
        assert_eq!(snapshot.bars[0].kind, LimitKind::FiveHour);
    }

    #[test]
    fn unpriced_models_union_over_this_weeks_sessions() {
        let x = finished("sx", "x", utc("2026-11-30T10:00:00Z"), 1);
        let y = finished("sy", "y", utc("2026-11-30T10:01:00Z"), 1);
        let z = finished("sz", "z", utc("2026-11-29T10:00:00Z"), 1);
        let snapshot = snapshot(&[x, y, z], &[], "2026-11-30T12:00:00Z", 0);
        assert_eq!(
            snapshot.unpriced_models,
            BTreeSet::from(["x".to_string(), "y".to_string()]),
            "a model whose only answer is from last week must not be flagged"
        );
        assert_eq!(
            snapshot.models_seen,
            BTreeSet::from(["x".to_string(), "y".to_string(), "z".to_string()])
        );
        assert!(
            snapshot.reported_models.is_empty(),
            "Claude Code never prices an answer, so no model it ran may read as priced by the agent"
        );
        assert_eq!(snapshot.rows.len(), 2);
    }

    #[test]
    fn activity_exactly_at_local_midnight_is_today() {
        let edge = finished("edge", OPUS, utc("2026-12-02T00:00:00Z"), 3);
        let snapshot = snapshot(&[edge], &[], "2026-12-02T12:00:00Z", 0);
        assert_eq!(snapshot.rows.len(), 1);
        assert!(within(snapshot.today_usd, 3.0));
    }

    #[test]
    fn activity_at_yesterday_2359_is_not_today() {
        let edge = finished("edge", OPUS, utc("2026-12-01T23:59:00Z"), 5);
        let snapshot = snapshot(&[edge], &[], "2026-12-02T12:00:00Z", 0);
        assert!(snapshot.rows.is_empty());
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 0.0 });
        assert!(within(snapshot.week_usd, 5.0));
    }

    #[test]
    fn the_local_timezone_moves_the_day_boundary() {
        let early = finished("early", OPUS, utc("2026-11-30T22:30:00Z"), 2);
        let snapshot = snapshot(&[early], &[], "2026-12-01T08:00:00Z", 3);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 2.0 });
    }

    #[test]
    fn today_is_the_local_date_when_utc_is_still_yesterday() {
        let early = finished("early", OPUS, utc("2026-11-30T21:30:00Z"), 2);
        let snapshot = snapshot(&[early], &[], "2026-11-30T22:30:00Z", 3);
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.collapsed, Collapsed::Idle { today_usd: 2.0 });
    }

    #[test]
    fn a_ring_carries_the_same_time_left_as_the_bar_of_its_window() {
        let limits = crate::limits::parse_claude_usage(include_str!(
            "../tests/fixtures/claude/get_usage.json"
        ))
        .expect("valid fixture");
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        let five_hour = snapshot.rings.five_hour.as_ref().expect("five hour ring");
        assert!(
            (five_hour.time_left_percent - snapshot.bars[0].time_left_percent).abs() < 1e-9,
            "{:?} against {:?}",
            five_hour.time_left_percent,
            snapshot.bars[0].time_left_percent
        );
        let week = snapshot.rings.week.as_ref().expect("week ring");
        assert!(
            (week.time_left_percent - snapshot.bars[1].time_left_percent).abs() < 1e-9,
            "{:?} against {:?}",
            week.time_left_percent,
            snapshot.bars[1].time_left_percent
        );
        assert!(
            (week.time_left_percent - 100.0 * 133.0 / 168.0).abs() < 1e-3,
            "{:?}",
            week.time_left_percent
        );
        assert!(
            (five_hour.time_left_percent - (100.0 - five_hour.used_percent)).abs() > 0.01,
            "the mark would just mirror the ring fill: {:?}",
            five_hour.time_left_percent
        );
    }

    #[test]
    fn a_sunday_message_is_out_of_a_monday_week() {
        let sun = finished("sun", OPUS, utc("2026-11-29T23:00:00Z"), 3);
        let snapshot = snapshot(&[sun], &[], "2026-11-30T10:00:00Z", 0);
        assert!(within(snapshot.week_usd, 0.0), "{:?}", snapshot.week_usd);
        assert!(snapshot.rows.is_empty());
    }

    #[test]
    fn a_monday_midnight_message_is_in_the_week() {
        let mon = finished("mon", OPUS, utc("2026-11-30T00:00:00Z"), 4);
        let snapshot = snapshot(&[mon], &[], "2026-12-06T12:00:00Z", 0);
        assert!(within(snapshot.week_usd, 4.0), "{:?}", snapshot.week_usd);
    }

    fn ring_shape(ring: &Option<LimitRing>) -> Option<(LimitKind, f64)> {
        ring.as_ref()
            .map(|ring| (ring.kind.clone(), ring.used_percent))
    }

    #[test]
    fn fixture_limits_give_two_bars_and_the_five_hour_ring() {
        let limits = crate::limits::parse_claude_usage(include_str!(
            "../tests/fixtures/claude/get_usage.json"
        ))
        .expect("valid fixture");
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 2);
        assert_eq!(snapshot.bars[0].kind, LimitKind::FiveHour);
        assert_eq!(snapshot.bars[1].kind, LimitKind::SevenDay);
        assert_eq!(
            ring_shape(&snapshot.rings.five_hour),
            Some((LimitKind::FiveHour, 23.0))
        );
        assert_eq!(
            ring_shape(&snapshot.rings.fuller),
            Some((LimitKind::FiveHour, 23.0))
        );
    }

    #[test]
    fn the_ring_can_come_from_a_model_window() {
        let limits = vec![
            five_hour(23.0, "2026-11-30T14:30:00Z"),
            seven_day(18.5, "2026-12-03T00:00:00Z"),
            model_window("fable", 95.0),
        ];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.bars.len(), 2);
        assert_eq!(
            ring_shape(&snapshot.rings.fuller),
            Some((LimitKind::SevenDayModel("fable".to_string()), 95.0))
        );
        assert_eq!(
            ring_shape(&snapshot.rings.week),
            Some((LimitKind::SevenDay, 18.5))
        );
    }

    #[test]
    fn model_windows_reach_the_usage_window_but_not_the_island_bars() {
        let limits = vec![
            five_hour(23.0, "2026-11-30T14:30:00Z"),
            seven_day(18.5, "2026-12-03T00:00:00Z"),
            model_window("fable", 95.0),
        ];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        let island_kinds: Vec<LimitKind> =
            snapshot.bars.iter().map(|bar| bar.kind.clone()).collect();
        assert_eq!(island_kinds, [LimitKind::FiveHour, LimitKind::SevenDay]);
        let usage_kinds: Vec<LimitKind> = snapshot
            .usage_window_bars()
            .into_iter()
            .map(|bar| bar.kind)
            .collect();
        assert_eq!(
            usage_kinds,
            [
                LimitKind::FiveHour,
                LimitKind::SevenDay,
                LimitKind::SevenDayModel("fable".to_string()),
            ]
        );
        let fable = &snapshot.model_bars[0];
        assert!((fable.remaining_percent - 5.0).abs() < 1e-9);
        assert_eq!(fable.resets_at, utc("2026-12-06T12:00:00+00:00"));
    }

    #[test]
    fn model_windows_alone_give_no_bars() {
        let limits = vec![model_window("opus", 90.0)];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert!(snapshot.bars.is_empty());
        assert_eq!(
            ring_shape(&snapshot.rings.fuller),
            Some((LimitKind::SevenDayModel("opus".to_string()), 90.0))
        );
    }

    #[test]
    fn both_limit_windows_fill_their_own_ring() {
        let limits = vec![
            five_hour(60.0, "2026-11-30T14:30:00Z"),
            seven_day(25.0, "2026-12-03T00:00:00Z"),
        ];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(
            ring_shape(&snapshot.rings.five_hour),
            Some((LimitKind::FiveHour, 60.0))
        );
        assert_eq!(
            ring_shape(&snapshot.rings.week),
            Some((LimitKind::SevenDay, 25.0))
        );
        assert_eq!(
            ring_shape(&snapshot.rings.fuller),
            Some((LimitKind::FiveHour, 60.0))
        );
    }

    #[test]
    fn fuller_takes_the_week_when_it_is_the_more_spent_window() {
        let limits = vec![
            five_hour(20.0, "2026-11-30T14:30:00Z"),
            seven_day(80.0, "2026-12-03T00:00:00Z"),
        ];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(
            ring_shape(&snapshot.rings.fuller),
            Some((LimitKind::SevenDay, 80.0))
        );
        assert_eq!(snapshot.rings.five_hour.unwrap().used_percent, 20.0);
    }

    #[test]
    fn a_single_week_window_fills_only_its_ring_and_fuller() {
        let limits = vec![seven_day(30.0, "2026-12-03T00:00:00Z")];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rings.five_hour, None);
        assert_eq!(snapshot.rings.week.unwrap().used_percent, 30.0);
        assert_eq!(snapshot.rings.fuller.unwrap().kind, LimitKind::SevenDay);
    }

    #[test]
    fn a_model_window_never_fills_the_week_ring() {
        let limits = vec![
            model_window("fable", 95.0),
            five_hour(10.0, "2026-11-30T14:30:00Z"),
        ];
        let snapshot = snapshot(&[], &limits, "2026-11-30T12:00:00Z", 0);
        assert_eq!(snapshot.rings.week, None);
        assert_eq!(snapshot.rings.five_hour.unwrap().used_percent, 10.0);
        assert_eq!(snapshot.rings.fuller.unwrap().used_percent, 95.0);
    }

    #[test]
    fn short_model_names_the_known_families() {
        let prices = PriceTable::embedded();
        assert_eq!(short_model(&prices, "claude-opus-5-5"), "opus");
        assert_eq!(short_model(&prices, "claude-fable-5-2"), "fable");
        assert_eq!(
            short_model(&prices, "qwen3.8-flash-next"),
            "qwen3.8-flash-next"
        );
    }

    #[test]
    fn short_model_checks_fable_first_and_ignores_case() {
        let prices = PriceTable::embedded();
        assert_eq!(short_model(&prices, "claude-sonnet-5-5"), "sonnet");
        assert_eq!(short_model(&prices, "claude-haiku-5-5"), "haiku");
        assert_eq!(short_model(&prices, "CLAUDE-OPUS-9"), "opus");
        assert_eq!(short_model(&prices, "fable-opus-mix"), "fable");
    }

    #[test]
    fn short_model_strips_the_provider_prefix_when_no_family_matches() {
        let prices = PriceTable::embedded();
        assert_eq!(
            short_model(&prices, "gateway/qwen3.8-flash-next"),
            "qwen3.8-flash-next"
        );
        assert_eq!(short_model(&prices, "plain-model"), "plain-model");
        assert_eq!(short_model(&prices, "a/b/c"), "c");
    }

    #[test]
    fn short_model_prefers_the_family_over_a_provider_prefix() {
        let prices = PriceTable::embedded();
        assert_eq!(
            short_model(&prices, "anthropic/claude-sonnet-5-5"),
            "sonnet"
        );
    }

    fn link(child: (Provider, &str), parent: (Provider, &str)) -> SessionLink {
        SessionLink {
            child: (child.0, child.1.to_string()),
            parent: (parent.0, parent.1.to_string()),
        }
    }

    fn opencode_running(id: &str, last: DateTime<Utc>, usd: u64) -> Session {
        let mut session = Session::new(Provider::OpenCode, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: last - TimeDelta::minutes(2),
                },
                assistant(last, "msg_1", OPUS, false, dollars(usd)),
            ],
        );
        session
    }

    fn opencode_finished(id: &str, at: DateTime<Utc>, usd: u64) -> Session {
        let mut session = Session::new(Provider::OpenCode, id.to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: at - TimeDelta::seconds(1),
                },
                assistant(at, "msg_1", OPUS, true, dollars(usd)),
            ],
        );
        session
    }

    fn linked(sessions: &[Session], links: &[SessionLink], now: &str) -> IslandSnapshot {
        build_snapshot(
            sessions,
            links,
            &prices(),
            &[],
            utc(now),
            &tz(0),
            SpeedWindows::default(),
        )
    }

    fn running_collapse(snapshot: &IslandSnapshot) -> (Vec<Provider>, f64, usize) {
        match &snapshot.collapsed {
            Collapsed::Running {
                providers,
                total_usd,
                count,
            } => (providers.clone(), *total_usd, *count),
            other => panic!("expected a running collapse, got {other:?}"),
        }
    }

    fn child_of_parent() -> [SessionLink; 1] {
        [link(
            (Provider::OpenCode, "ses_child"),
            (Provider::Claude, "parent"),
        )]
    }

    #[test]
    fn a_running_child_folds_into_its_finished_parent_row() {
        let parent = titled(
            finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
            "thread",
        );
        let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
        let other = finished("other", OPUS, utc("2026-12-02T11:30:00Z"), 1);
        let snapshot = linked(
            &[parent, child, other],
            &child_of_parent(),
            "2026-12-02T12:00:00Z",
        );
        assert_eq!(snapshot.rows.len(), 2);
        let row = &snapshot.rows[0];
        assert_eq!(row.name, "thread");
        assert_eq!(row.provider, Provider::Claude);
        assert_eq!(row.model, "opus");
        assert!(within(row.cost_usd, 5.0), "{}", row.cost_usd);
        assert_eq!(row.running_since, Some(utc("2026-12-02T11:56:00Z")));
        assert_eq!(row.last_activity, Some(utc("2026-12-02T11:58:00Z")));
        let (providers, total_usd, count) = running_collapse(&snapshot);
        assert_eq!(providers, vec![Provider::OpenCode]);
        assert!(within(total_usd, 5.0), "{total_usd}");
        assert_eq!(count, 1);
    }

    #[test]
    fn a_running_child_shows_as_a_child_of_its_thread_row() {
        let parent = titled(
            finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
            "thread",
        );
        let child = titled(
            opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3),
            "qwen",
        );
        let other = finished("other", OPUS, utc("2026-12-02T11:30:00Z"), 1);
        let snapshot = linked(
            &[parent, child, other],
            &child_of_parent(),
            "2026-12-02T12:00:00Z",
        );
        assert_eq!(snapshot.rows.len(), 2);
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert_eq!(children[0].provider, Provider::OpenCode);
        assert_eq!(children[0].name, "qwen");
        assert_eq!(children[0].model, "opus");
        assert!(
            within(children[0].cost_usd, 3.0),
            "{:?}",
            children[0].cost_usd
        );
        assert_eq!(children[0].running_since, Some(utc("2026-12-02T11:56:00Z")));
        assert_eq!(children[0].last_activity, Some(utc("2026-12-02T11:58:00Z")));
        assert!(children[0].children.is_empty());
        assert!(snapshot.rows[1].children.is_empty());
    }

    #[test]
    fn a_finished_thread_row_carries_no_children() {
        let parent = finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2);
        let child = opencode_finished("ses_child", utc("2026-12-02T11:50:00Z"), 3);
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert!(snapshot.rows[0].children.is_empty());
        assert!(within(snapshot.rows[0].cost_usd, 5.0));
    }

    #[test]
    fn running_children_are_ordered_by_their_start() {
        let parent = titled(
            finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
            "thread",
        );
        let late = titled(
            opencode_running("ses_alpha", utc("2026-12-02T11:58:00Z"), 1),
            "late",
        );
        let early = titled(
            opencode_running("ses_omega", utc("2026-12-02T11:57:00Z"), 1),
            "early",
        );
        let links = [
            link(
                (Provider::OpenCode, "ses_alpha"),
                (Provider::Claude, "parent"),
            ),
            link(
                (Provider::OpenCode, "ses_omega"),
                (Provider::Claude, "parent"),
            ),
        ];
        let snapshot = linked(&[parent, late, early], &links, "2026-12-02T12:00:00Z");
        let names: Vec<String> = snapshot.rows[0]
            .children
            .iter()
            .map(|child| child.name.clone())
            .collect();
        assert_eq!(names, vec!["early".to_string(), "late".to_string()]);
    }

    #[test]
    fn children_with_the_same_start_order_by_key() {
        let parent = titled(
            finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
            "thread",
        );
        let b = titled(
            opencode_running("ses_b", utc("2026-12-02T11:58:00Z"), 1),
            "bee",
        );
        let a = titled(
            opencode_running("ses_a", utc("2026-12-02T11:58:00Z"), 1),
            "ay",
        );
        let links = [
            link((Provider::OpenCode, "ses_b"), (Provider::Claude, "parent")),
            link((Provider::OpenCode, "ses_a"), (Provider::Claude, "parent")),
        ];
        let snapshot = linked(&[parent, b, a], &links, "2026-12-02T12:00:00Z");
        let names: Vec<String> = snapshot.rows[0]
            .children
            .iter()
            .map(|child| child.name.clone())
            .collect();
        assert_eq!(names, vec!["ay".to_string(), "bee".to_string()]);
    }

    #[test]
    fn the_root_never_shows_as_its_own_child() {
        let parent = titled(
            running("parent", OPUS, utc("2026-12-02T11:55:00Z"), 2),
            "thread",
        );
        let child = titled(
            opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3),
            "qwen",
        );
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        let names: Vec<&str> = snapshot.rows[0]
            .children
            .iter()
            .map(|child| child.name.as_str())
            .collect();
        assert_eq!(names, vec!["qwen"]);
    }

    #[test]
    fn children_add_no_rows_and_each_running_child_counts_as_an_agent() {
        let parent = titled(
            finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
            "thread",
        );
        let one = titled(
            opencode_running("ses_one", utc("2026-12-02T11:57:00Z"), 1),
            "one",
        );
        let two = titled(
            opencode_running("ses_two", utc("2026-12-02T11:58:00Z"), 1),
            "two",
        );
        let links = [
            link(
                (Provider::OpenCode, "ses_one"),
                (Provider::Claude, "parent"),
            ),
            link(
                (Provider::OpenCode, "ses_two"),
                (Provider::Claude, "parent"),
            ),
        ];
        let snapshot = linked(&[parent, one, two], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].children.len(), 2);
        let (providers, total, count) = running_collapse(&snapshot);
        assert_eq!(providers, vec![Provider::OpenCode]);
        assert!(within(total, 4.0), "{total}");
        assert_eq!(
            count, 2,
            "the idle parent is not working; its two running children are"
        );
    }

    #[test]
    fn a_running_thread_counts_its_parent_and_its_child_and_marks_every_running_provider() {
        let parent = running("parent", OPUS, utc("2026-12-02T11:55:00Z"), 2);
        let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
        let snapshot = linked(&[child, parent], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "parent");
        assert_eq!(
            snapshot.rows[0].running_since,
            Some(utc("2026-12-02T11:53:00Z"))
        );
        let (providers, total_usd, count) = running_collapse(&snapshot);
        assert_eq!(providers, vec![Provider::Claude, Provider::OpenCode]);
        assert!(within(total_usd, 5.0), "{total_usd}");
        assert_eq!(count, 2);
    }

    #[test]
    fn a_finished_child_adds_no_provider_mark() {
        let parent = running("parent", OPUS, utc("2026-12-02T11:58:00Z"), 2);
        let child = opencode_finished("ses_child", utc("2026-12-02T11:50:00Z"), 3);
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert!(within(snapshot.rows[0].cost_usd, 5.0));
        let (providers, _, count) = running_collapse(&snapshot);
        assert_eq!(providers, vec![Provider::Claude]);
        assert_eq!(count, 1);
    }

    #[test]
    fn a_child_whose_parent_is_absent_keeps_its_own_row() {
        let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
        let other = finished("other", OPUS, utc("2026-12-02T11:30:00Z"), 1);
        let links = [link(
            (Provider::OpenCode, "ses_child"),
            (Provider::Claude, "gone"),
        )];
        let snapshot = linked(&[child, other], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(snapshot.rows[0].provider, Provider::OpenCode);
        assert!(within(snapshot.rows[0].cost_usd, 3.0));
    }

    #[test]
    fn a_chain_folds_into_the_topmost_present_parent() {
        let top = finished("top", OPUS, utc("2026-12-02T11:00:00Z"), 1);
        let middle = finished("middle", OPUS, utc("2026-12-02T11:10:00Z"), 2);
        let leaf = opencode_finished("ses_leaf", utc("2026-12-02T11:20:00Z"), 4);
        let links = [
            link(
                (Provider::OpenCode, "ses_leaf"),
                (Provider::Claude, "middle"),
            ),
            link((Provider::Claude, "middle"), (Provider::Claude, "top")),
            link((Provider::Claude, "top"), (Provider::Claude, "not loaded")),
        ];
        let snapshot = linked(&[leaf, middle, top], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "top");
        assert!(within(snapshot.rows[0].cost_usd, 7.0));
        assert_eq!(
            snapshot.rows[0].last_activity,
            Some(utc("2026-12-02T11:20:00Z"))
        );
    }

    #[test]
    fn a_two_session_cycle_folds_into_one_row() {
        let a = finished("aa", OPUS, utc("2026-12-02T11:00:00Z"), 1);
        let b = finished("bb", OPUS, utc("2026-12-02T11:10:00Z"), 2);
        let links = [
            link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
            link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
        ];
        let snapshot = linked(&[b, a], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "aa");
        assert!(within(snapshot.rows[0].cost_usd, 3.0));
    }

    #[test]
    fn a_self_link_and_a_link_into_a_cycle_terminate() {
        let a = finished("aa", OPUS, utc("2026-12-02T11:00:00Z"), 1);
        let b = finished("bb", OPUS, utc("2026-12-02T11:10:00Z"), 2);
        let c = finished("cc", OPUS, utc("2026-12-02T11:20:00Z"), 4);
        let d = finished("dd", OPUS, utc("2026-12-02T11:30:00Z"), 8);
        let links = [
            link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
            link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
            link((Provider::Claude, "cc"), (Provider::Claude, "bb")),
            link((Provider::Claude, "dd"), (Provider::Claude, "dd")),
        ];
        let snapshot = linked(&[d, c, b, a], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 2);
        assert_eq!(snapshot.rows[0].name, "dd");
        assert!(within(snapshot.rows[0].cost_usd, 8.0));
        assert_eq!(snapshot.rows[1].name, "aa");
        assert!(within(snapshot.rows[1].cost_usd, 7.0));
    }

    #[test]
    fn folding_leaves_the_day_and_week_totals_alone() {
        let sessions = || {
            vec![
                finished("parent", OPUS, utc("2026-12-02T11:00:00Z"), 2),
                opencode_finished("ses_child", utc("2026-12-01T11:00:00Z"), 3),
            ]
        };
        let folded = linked(&sessions(), &child_of_parent(), "2026-12-02T12:00:00Z");
        let plain = linked(&sessions(), &[], "2026-12-02T12:00:00Z");
        assert_eq!(folded.rows.len(), 1);
        assert!(within(folded.rows[0].cost_usd, 5.0));
        assert!(within(folded.today_usd, 2.0));
        assert!(within(folded.week_usd, 5.0));
        assert!(within(folded.today_usd, plain.today_usd));
        assert!(within(folded.week_usd, plain.week_usd));
        assert_eq!(folded.models_seen, plain.models_seen);
        assert_eq!(folded.collapsed, Collapsed::Idle { today_usd: 2.0 });
    }

    #[test]
    fn a_parent_from_yesterday_shows_today_through_its_child() {
        let parent = finished("parent", OPUS, utc("2026-12-01T11:00:00Z"), 2);
        let child = opencode_finished("ses_child", utc("2026-12-02T11:00:00Z"), 3);
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "parent");
        assert!(within(snapshot.rows[0].cost_usd, 5.0));
    }

    #[test]
    fn folded_children_free_room_under_the_row_limit() {
        let mut sessions: Vec<Session> = (0..8)
            .map(|n| {
                finished(
                    &format!("s{n}"),
                    OPUS,
                    utc(&format!("2026-11-30T10:0{n}:00Z")),
                    1,
                )
            })
            .collect();
        sessions.push(opencode_finished("ses_x", utc("2026-11-30T10:09:00Z"), 1));
        let links = [link(
            (Provider::OpenCode, "ses_x"),
            (Provider::Claude, "s0"),
        )];
        let snapshot = linked(&sessions, &links, "2026-11-30T12:00:00Z");
        assert_eq!(snapshot.rows.len(), MAX_ROWS);
        assert_eq!(snapshot.hidden_rows, 0);
        assert_eq!(snapshot.rows[0].name, "s0");
    }

    #[test]
    fn a_chain_with_an_absent_middle_folds_into_the_present_top() {
        let top = finished("top", OPUS, utc("2026-12-02T11:00:00Z"), 1);
        let leaf = opencode_finished("ses_leaf", utc("2026-12-02T11:20:00Z"), 4);
        let links = [
            link(
                (Provider::OpenCode, "ses_leaf"),
                (Provider::Claude, "middle"),
            ),
            link((Provider::Claude, "middle"), (Provider::Claude, "top")),
        ];
        let snapshot = linked(&[leaf, top], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "top");
        assert!(within(snapshot.rows[0].cost_usd, 5.0));
    }

    #[test]
    fn a_child_under_two_parents_folds_into_the_last_linked_one() {
        let sessions = || {
            vec![
                finished("pa", OPUS, utc("2026-12-02T11:00:00Z"), 1),
                finished("pb", OPUS, utc("2026-12-02T11:05:00Z"), 2),
                opencode_finished("ses_c", utc("2026-12-02T11:10:00Z"), 4),
            ]
        };
        let to_a = link((Provider::OpenCode, "ses_c"), (Provider::Claude, "pa"));
        let to_b = link((Provider::OpenCode, "ses_c"), (Provider::Claude, "pb"));
        let into_b = linked(
            &sessions(),
            &[to_a.clone(), to_b.clone()],
            "2026-12-02T12:00:00Z",
        );
        let into_a = linked(&sessions(), &[to_b, to_a], "2026-12-02T12:00:00Z");
        let cost_of = |snapshot: &IslandSnapshot, name: &str| {
            snapshot
                .rows
                .iter()
                .find(|row| row.name == name)
                .map(|row| row.cost_usd)
        };
        assert_eq!(cost_of(&into_b, "pb"), Some(6.0));
        assert_eq!(cost_of(&into_b, "pa"), Some(1.0));
        assert_eq!(cost_of(&into_a, "pa"), Some(5.0));
        assert_eq!(cost_of(&into_a, "pb"), Some(2.0));
    }

    #[test]
    fn a_parent_with_only_last_week_activity_lends_nothing_to_the_row() {
        let sessions = |with_parent: bool| {
            let mut sessions = vec![opencode_running(
                "ses_child",
                utc("2026-12-02T11:58:00Z"),
                3,
            )];
            if with_parent {
                sessions.push(finished("parent", OPUS, utc("2026-11-29T20:00:00Z"), 50));
            }
            sessions
        };
        let loaded = linked(&sessions(true), &child_of_parent(), "2026-12-02T12:00:00Z");
        let forgotten = linked(&sessions(false), &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(loaded.rows.len(), 1);
        assert_eq!(loaded.rows[0].provider, Provider::OpenCode);
        assert!(within(loaded.rows[0].cost_usd, 3.0));
        assert_eq!(loaded.rows, forgotten.rows);
        assert!(within(loaded.week_usd, 3.0));
    }

    #[test]
    fn a_cycle_entered_from_a_lower_key_is_rooted_at_the_cycle_minimum() {
        let entry = finished("a0", OPUS, utc("2026-12-02T11:00:00Z"), 1);
        let b = finished("bb", OPUS, utc("2026-12-02T11:10:00Z"), 2);
        let c = finished("cc", OPUS, utc("2026-12-02T11:20:00Z"), 4);
        let links = [
            link((Provider::Claude, "a0"), (Provider::Claude, "bb")),
            link((Provider::Claude, "bb"), (Provider::Claude, "cc")),
            link((Provider::Claude, "cc"), (Provider::Claude, "bb")),
        ];
        let snapshot = linked(&[entry, b, c], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "bb");
        assert!(within(snapshot.rows[0].cost_usd, 7.0));
    }

    #[test]
    fn a_folded_row_takes_provider_and_model_from_its_root_in_the_middle() {
        let first = finished("first", "claude-sonnet-x", utc("2026-12-02T11:00:00Z"), 1);
        let root = opencode_finished("ses_root", utc("2026-12-02T11:05:00Z"), 2);
        let last = finished("last", "claude-haiku-x", utc("2026-12-02T11:10:00Z"), 1);
        let links = [
            link(
                (Provider::Claude, "first"),
                (Provider::OpenCode, "ses_root"),
            ),
            link((Provider::Claude, "last"), (Provider::OpenCode, "ses_root")),
        ];
        let snapshot = linked(&[first, root, last], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "ses_root");
        assert_eq!(snapshot.rows[0].provider, Provider::OpenCode);
        assert_eq!(snapshot.rows[0].model, "opus");
    }

    #[test]
    fn a_chain_whose_top_is_from_last_week_roots_at_the_highest_eligible() {
        let leaf = opencode_finished("ses_leaf", utc("2026-12-02T11:20:00Z"), 4);
        let middle = finished("middle", OPUS, utc("2026-12-01T11:00:00Z"), 2);
        let top = finished("top", OPUS, utc("2026-11-27T11:00:00Z"), 50);
        let links = [
            link(
                (Provider::OpenCode, "ses_leaf"),
                (Provider::Claude, "middle"),
            ),
            link((Provider::Claude, "middle"), (Provider::Claude, "top")),
        ];
        let snapshot = linked(&[leaf, middle, top], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "middle");
        assert!(within(snapshot.rows[0].cost_usd, 6.0));
        assert!(within(snapshot.week_usd, 6.0));
    }

    #[test]
    fn a_cycle_with_one_eligible_member_roots_at_it() {
        let old = finished("aa", OPUS, utc("2026-11-27T11:00:00Z"), 50);
        let fresh = finished("bb", OPUS, utc("2026-12-02T11:00:00Z"), 2);
        let entry = opencode_finished("ses_e", utc("2026-12-02T11:30:00Z"), 4);
        let links = [
            link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
            link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
            link((Provider::OpenCode, "ses_e"), (Provider::Claude, "aa")),
        ];
        let snapshot = linked(&[old, fresh, entry], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "bb");
        assert!(within(snapshot.rows[0].cost_usd, 6.0));
    }

    #[test]
    fn a_cycle_of_last_week_members_leaves_its_entry_its_own_row() {
        let a = finished("aa", OPUS, utc("2026-11-27T11:00:00Z"), 50);
        let b = finished("bb", OPUS, utc("2026-11-27T12:00:00Z"), 60);
        let entry = opencode_finished("ses_e", utc("2026-12-02T11:30:00Z"), 4);
        let links = [
            link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
            link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
            link((Provider::OpenCode, "ses_e"), (Provider::Claude, "aa")),
        ];
        let snapshot = linked(&[a, b, entry], &links, "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].provider, Provider::OpenCode);
        assert!(within(snapshot.rows[0].cost_usd, 4.0));
    }

    #[test]
    fn a_parent_running_across_monday_midnight_stays_the_root() {
        let parent = running("parent", OPUS, utc("2026-11-29T23:59:30Z"), 2);
        let child = opencode_running("ses_child", utc("2026-11-30T00:00:30Z"), 3);
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-11-30T00:01:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "parent");
        let (_, total, count) = running_collapse(&snapshot);
        assert_eq!(count, 2);
        assert!(within(total, 5.0));
    }

    #[test]
    fn a_parent_active_exactly_at_the_week_start_is_a_root() {
        let parent = finished("parent", OPUS, utc("2026-11-30T00:00:00Z"), 2);
        let child = opencode_finished("ses_child", utc("2026-12-02T11:00:00Z"), 3);
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert_eq!(snapshot.rows[0].name, "parent");
        assert!(within(snapshot.rows[0].cost_usd, 5.0));
    }

    #[test]
    fn a_last_week_child_adds_nothing_to_a_today_parent() {
        let parent = finished("parent", OPUS, utc("2026-12-02T11:00:00Z"), 2);
        let child = opencode_finished("ses_child", utc("2026-11-28T11:00:00Z"), 40);
        let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
        assert!(
            within(snapshot.rows[0].cost_usd, 2.0),
            "{:?}",
            snapshot.rows
        );
    }

    fn long_chain(length: usize, closed: bool) -> (Vec<Session>, Vec<SessionLink>) {
        let sessions = (0..length)
            .map(|n| {
                finished(
                    &format!("c{n}"),
                    OPUS,
                    utc("2026-12-02T06:00:00Z") + TimeDelta::seconds(n as i64),
                    1,
                )
            })
            .collect();
        let mut links: Vec<SessionLink> = (1..length)
            .map(|n| {
                link(
                    (Provider::Claude, &format!("c{n}")),
                    (Provider::Claude, &format!("c{}", n - 1)),
                )
            })
            .collect();
        if closed {
            links.push(link(
                (Provider::Claude, "c0"),
                (Provider::Claude, &format!("c{}", length - 1)),
            ));
        }
        (sessions, links)
    }

    fn timed_single_row(sessions: &[Session], links: &[SessionLink], label: &str) {
        let started = std::time::Instant::now();
        let snapshot = linked(sessions, links, "2026-12-02T12:00:00Z");
        eprintln!("{label}: {:?}", started.elapsed());
        assert_eq!(snapshot.rows.len(), 1);
        assert_eq!(snapshot.rows[0].name, "c0");
        assert!(within(snapshot.rows[0].cost_usd, sessions.len() as f64));
    }

    #[test]
    fn a_ten_thousand_long_chain_builds_one_row() {
        let (sessions, links) = long_chain(10_000, false);
        timed_single_row(&sessions, &links, "chain of 10 000");
    }

    #[test]
    fn a_ten_thousand_ring_builds_one_row() {
        let (sessions, links) = long_chain(10_000, true);
        timed_single_row(&sessions, &links, "ring of 10 000");
    }

    #[test]
    fn week_start_is_monday_midnight_for_a_wednesday() {
        assert_eq!(
            week_start(utc("2026-11-25T06:20:00Z"), &tz(0)),
            utc("2026-11-23T00:00:00Z")
        );
    }

    #[test]
    fn week_start_of_monday_midnight_is_itself() {
        assert_eq!(
            week_start(utc("2026-11-23T00:00:00Z"), &tz(0)),
            utc("2026-11-23T00:00:00Z")
        );
    }

    #[test]
    fn week_start_of_sunday_evening_is_the_same_monday() {
        assert_eq!(
            week_start(utc("2026-11-29T23:59:59Z"), &tz(0)),
            utc("2026-11-23T00:00:00Z")
        );
    }

    #[test]
    fn week_start_follows_the_local_week_ahead_of_utc() {
        assert_eq!(
            week_start(utc("2026-11-22T22:00:00Z"), &tz(3)),
            utc("2026-11-22T21:00:00Z")
        );
    }

    #[test]
    fn week_start_follows_the_local_week_behind_utc() {
        assert_eq!(
            week_start(utc("2026-11-23T03:00:00Z"), &tz(-5)),
            utc("2026-11-16T05:00:00Z")
        );
    }

    #[test]
    fn fill_month_adds_complete_ledger_days_to_the_week_money() {
        let sessions = month_sessions();
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        let ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: true,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        let expected = snapshot.week_usd
            + ledger.cost(
                &share_prices(),
                add_days(utc("2026-12-02T12:00:00Z").date_naive(), -29),
                utc("2026-11-30T00:00:00Z").date_naive(),
            );
        assert!(within(snapshot.month_usd.unwrap(), expected));
        assert!(within(
            share_sum(&snapshot.month_models),
            snapshot.month_usd.unwrap()
        ));
        assert!(within(
            share_sum(&snapshot.month_agents),
            snapshot.month_usd.unwrap()
        ));
        assert_eq!(labels(&snapshot.month_agents), ["Claude", "OpenCode"]);
    }

    #[test]
    fn fill_month_merges_week_model_labels_with_ledger_model_labels() {
        let sessions = month_sessions();
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        let ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: true,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        let mut labels_of_month = labels(&snapshot.month_models);
        labels_of_month.sort_unstable();
        let mut labels_of_week = labels(&snapshot.week_models);
        labels_of_week.sort_unstable();
        assert_eq!(labels_of_month, labels_of_week);
    }

    #[test]
    fn fill_month_clears_the_month_when_one_day_is_missing() {
        let sessions = month_sessions();
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
        ledger.remove(utc("2026-11-24T12:00:00Z").date_naive());
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: true,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        assert_eq!(snapshot.month_usd, None);
        assert!(snapshot.month_models.is_empty());
        assert!(snapshot.month_agents.is_empty());
    }

    #[test]
    fn fill_month_ignores_days_outside_the_month_window() {
        let sessions = month_sessions();
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
        let outside = LedgerDay {
            start: utc("2020-01-01T00:00:00Z"),
            end: utc("2020-01-02T00:00:00Z"),
            rows: vec![LedgerRow {
                provider: Provider::Claude,
                model: OPUS.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: usage(dollars(100)),
                unreported: TokenUsage::default(),
                reported_usd: 0.0,
            }],
            claude_absent: false,
        };
        ledger.insert(utc("2026-11-02T12:00:00Z").date_naive(), outside.clone());
        ledger.insert(utc("2026-12-01T12:00:00Z").date_naive(), outside.clone());
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: true,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        let expected = snapshot.week_usd
            + ledger.cost(
                &share_prices(),
                add_days(utc("2026-12-02T12:00:00Z").date_naive(), -29),
                utc("2026-11-30T00:00:00Z").date_naive(),
            );
        assert!(within(snapshot.month_usd.unwrap(), expected));
    }

    #[test]
    fn sync_plan_defers_yesterday_capture_until_the_grace_passed() {
        let plan = ledger_sync_plan(
            utc("2026-11-30T00:01:00Z"),
            &tz(0),
            &Ledger::new(BTreeMap::new(), Vec::new()),
            utc("2026-11-23T00:00:00Z"),
            utc("2026-11-30T00:00:00Z"),
            &[],
            true,
        );
        assert!(
            !plan
                .capture_dates
                .contains(&utc("2026-11-29T00:00:00Z").date_naive())
        );
        assert!(
            plan.capture_dates
                .contains(&utc("2026-11-28T00:00:00Z").date_naive())
        );
        assert_eq!(plan.memory_forget, utc("2026-11-29T00:00:00Z"));
    }

    #[test]
    fn sync_plan_forgets_to_the_week_start_once_yesterday_is_captured() {
        let plan = ledger_sync_plan(
            utc("2026-11-30T00:31:00Z"),
            &tz(0),
            &Ledger::new(BTreeMap::new(), Vec::new()),
            utc("2026-11-23T00:00:00Z"),
            utc("2026-11-30T00:00:00Z"),
            &[],
            true,
        );
        assert!(
            plan.capture_dates
                .contains(&utc("2026-11-29T00:00:00Z").date_naive())
        );
        assert_eq!(plan.memory_forget, utc("2026-11-30T00:00:00Z"));
    }

    #[test]
    fn sync_plan_backfills_from_the_first_day_the_memory_misses() {
        let plan = ledger_sync_plan(
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
            &Ledger::new(BTreeMap::new(), Vec::new()),
            utc("2026-11-30T00:00:00Z"),
            utc("2026-11-30T00:00:00Z"),
            &[],
            true,
        );
        assert_eq!(
            plan.backfill_dates.first(),
            Some(&utc("2026-11-03T12:00:00Z").date_naive())
        );
        assert_eq!(
            plan.backfill_dates.last(),
            Some(&utc("2026-11-29T12:00:00Z").date_naive())
        );
        assert_eq!(plan.backfill_dates.len(), 27);
        assert_eq!(
            plan.capture_dates,
            vec![
                utc("2026-11-30T12:00:00Z").date_naive(),
                utc("2026-12-01T12:00:00Z").date_naive()
            ]
        );
    }

    #[test]
    fn sync_plan_skips_backfill_when_the_memory_covers_the_window() {
        let plan = ledger_sync_plan(
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
            &Ledger::new(BTreeMap::new(), Vec::new()),
            utc("2026-11-03T00:00:00Z"),
            utc("2026-11-30T00:00:00Z"),
            &[],
            true,
        );
        assert!(plan.backfill_dates.is_empty());
        assert!(!plan.capture_dates.is_empty());
    }

    #[test]
    fn sync_plan_prunes_the_ledger_thirty_five_days_back() {
        let plan = ledger_sync_plan(
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
            &Ledger::new(BTreeMap::new(), Vec::new()),
            utc("2026-11-30T00:00:00Z"),
            utc("2026-11-30T00:00:00Z"),
            &[],
            true,
        );
        assert_eq!(
            plan.ledger_prune_before,
            utc("2026-10-28T12:00:00Z").date_naive()
        );
    }

    #[test]
    fn sync_plan_ignores_days_the_ledger_already_has() {
        let sessions = month_sessions();
        let plan = ledger_sync_plan(
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
            &full_ledger(&sessions, "2026-12-02T12:00:00Z"),
            utc("2026-11-03T00:00:00Z"),
            utc("2026-11-30T00:00:00Z"),
            &[],
            true,
        );
        assert!(plan.capture_dates.is_empty());
        assert!(plan.backfill_dates.is_empty());
        assert_eq!(plan.memory_forget, utc("2026-11-30T00:00:00Z"));
    }

    #[test]
    fn the_plan_backfills_sunday_on_monday_before_the_grace() {
        let now = utc("2026-11-30T00:00:30Z");
        let week = week_start(now, &tz(0));
        let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
        let mut date = naive(2026, 11, 1);
        while date < naive(2026, 11, 29) {
            let (start, end) = day_bounds(date, &tz(0));
            ledger.insert(
                date,
                LedgerDay {
                    start,
                    end,
                    rows: Vec::new(),
                    claude_absent: false,
                },
            );
            date = add_days(date, 1);
        }
        let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[], true);
        assert_eq!(plan.capture_dates, Vec::<NaiveDate>::new());
        assert!(
            plan.backfill_dates.is_empty(),
            "Sunday ended 30 s ago and goes to a one-shot backfill without the grace"
        );
        assert_eq!(plan.memory_forget, naive_midnight(2026, 11, 29));
    }

    #[test]
    fn closed_days_of_this_week_are_captured_as_the_brief_says() {
        let now = utc("2026-12-02T12:00:00Z");
        let week = week_start(now, &tz(0));
        let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
        let mut date = naive(2026, 11, 1);
        while date < naive(2026, 11, 30) {
            let (start, end) = day_bounds(date, &tz(0));
            ledger.insert(
                date,
                LedgerDay {
                    start,
                    end,
                    rows: Vec::new(),
                    claude_absent: false,
                },
            );
            date = add_days(date, 1);
        }
        let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[], true);
        assert_eq!(
            plan.capture_dates,
            vec![naive(2026, 11, 30), naive(2026, 12, 1)],
            "closed days of the current week stay out of the ledger until Monday"
        );
    }

    #[test]
    fn sync_plan_holds_a_closed_day_while_a_turn_started_before_the_day_ended() {
        let now = utc("2026-12-01T00:31:00Z");
        let week = week_start(now, &tz(0));
        let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
        let mut date = naive(2026, 11, 1);
        while date < naive(2026, 11, 30) {
            let (start, end) = day_bounds(date, &tz(0));
            ledger.insert(
                date,
                LedgerDay {
                    start,
                    end,
                    rows: Vec::new(),
                    claude_absent: false,
                },
            );
            date = add_days(date, 1);
        }
        let blocked = utc("2026-11-30T23:50:00Z");
        let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[blocked], true);
        assert!(plan.capture_dates.is_empty());
        assert!(
            plan.backfill_dates.is_empty(),
            "a day the memory holds must not go to the logs backfill while a turn runs"
        );
        assert_eq!(plan.memory_forget, naive_midnight(2026, 11, 30));
        let after_end = utc("2026-12-01T00:10:00Z");
        let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[after_end], true);
        assert_eq!(plan.capture_dates, vec![naive(2026, 11, 30)]);
        assert_eq!(plan.memory_forget, week);
    }

    #[test]
    fn sync_plan_holds_closed_days_while_the_memory_is_not_whole() {
        let now = utc("2026-12-01T00:31:00Z");
        let week = week_start(now, &tz(0));
        let mut ledger = Ledger::new(PriceTable::embedded().tiers(), Vec::new());
        let mut date = naive(2026, 11, 1);
        while date < naive(2026, 11, 30) {
            let (start, end) = day_bounds(date, &tz(0));
            ledger.insert(
                date,
                LedgerDay {
                    start,
                    end,
                    rows: Vec::new(),
                    claude_absent: false,
                },
            );
            date = add_days(date, 1);
        }
        let plan = ledger_sync_plan(now, &tz(0), &ledger, week, week, &[], false);
        assert!(plan.capture_dates.is_empty());
        assert!(plan.backfill_dates.is_empty());
        assert_eq!(plan.memory_forget, naive_midnight(2026, 11, 30));
    }

    #[test]
    fn fill_month_dashes_the_month_while_the_memory_is_not_whole() {
        let sessions = month_sessions();
        let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
        ledger.remove(utc("2026-11-30T12:00:00Z").date_naive());
        let mut whole = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        fill_month(
            &mut whole,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: true,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        assert!(whole.month_usd.is_some());
        let mut partial = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        fill_month(
            &mut partial,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: false,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        assert_eq!(partial.month_usd, None);
        assert!(partial.month_models.is_empty());
        assert!(partial.month_agents.is_empty());
    }

    #[test]
    fn fill_month_counts_thirty_local_days_including_the_oldest_one() {
        let now = utc("2026-12-02T18:00:00Z");
        let today = now.date_naive();
        let mut daily = Session::new(Provider::Claude, "daily".to_string());
        for offset in 0..30 {
            let date = add_days(today, -offset);
            let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
            push(
                &mut daily,
                [assistant(
                    noon,
                    &format!("msg_{offset}"),
                    OPUS,
                    true,
                    dollars(1),
                )],
            );
        }
        for offset in 30..32 {
            let date = add_days(today, -offset);
            let noon = day_bounds(date, &tz(0)).0 + TimeDelta::hours(12);
            push(
                &mut daily,
                [assistant(
                    noon,
                    &format!("msg_old_{offset}"),
                    OPUS,
                    true,
                    dollars(50),
                )],
            );
        }
        let sessions = vec![daily];
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T18:00:00Z");
        let ledger = Ledger::new(share_prices().tiers(), Vec::new());
        let window_start = day_bounds(add_days(today, -(LEDGER_MONTH_DAYS - 1)), &tz(0)).0;
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: window_start,
                whole: true,
            },
            now,
            &tz(0),
        );
        let month = snapshot.month_usd.expect("memory holds the whole month");
        assert!(
            within(month, 30.0),
            "the month must hold every one of the thirty local days: {month}"
        );
    }

    #[test]
    fn fill_month_stops_pricing_days_it_will_discard() {
        let sessions = month_sessions();
        let ledger = Ledger::new(share_prices().tiers(), Vec::new());
        let for_memory = |whole: bool| {
            SUMMARIZE_CALLS.with(|calls| calls.set(0));
            let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
            fill_month(
                &mut snapshot,
                sessions.iter(),
                &ledger,
                &share_prices(),
                Memory {
                    since: utc("2026-11-03T00:00:00Z"),
                    whole,
                },
                utc("2026-12-02T12:00:00Z"),
                &tz(0),
            );
            SUMMARIZE_CALLS.with(|calls| calls.get())
        };
        assert_eq!(
            for_memory(false),
            1,
            "the scan must stop at the first day it cannot price"
        );
        assert_eq!(for_memory(true), LEDGER_MONTH_DAYS as usize);
    }

    fn naive_midnight(year: i32, month: u32, day: u32) -> DateTime<Utc> {
        let (start, _) = day_bounds(naive(year, month, day), &tz(0));
        start
    }

    fn month_sessions() -> Vec<Session> {
        let mut old = Session::new(Provider::Claude, "old".to_string());
        push(
            &mut old,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-11-24T09:59:00Z"),
                },
                assistant(
                    utc("2026-11-24T10:00:00Z"),
                    "msg_old",
                    OPUS,
                    true,
                    dollars(2),
                ),
            ],
        );
        let mut recent = Session::new(Provider::OpenCode, "recent".to_string());
        push(
            &mut recent,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T09:59:00Z"),
                },
                assistant(
                    utc("2026-12-01T10:00:00Z"),
                    "msg_recent",
                    "claude-sonnet-5-5",
                    true,
                    dollars(1),
                ),
            ],
        );
        let mut open_today = Session::new(Provider::Claude, "today".to_string());
        push(
            &mut open_today,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:59:00Z"),
                },
                assistant(
                    utc("2026-12-02T10:00:00Z"),
                    "msg_today",
                    OPUS,
                    true,
                    dollars(1),
                ),
            ],
        );
        vec![old, recent, open_today]
    }

    fn full_ledger(sessions: &[Session], now: &str) -> Ledger {
        let zone = tz(0);
        let prices = share_prices();
        let today = utc(now).date_naive();
        let mut ledger = Ledger::new(prices.tiers(), Vec::new());
        let mut date = add_days(today, -(LEDGER_MONTH_DAYS - 1));
        while date < today {
            let (start, end) = day_bounds(date, &zone);
            ledger.insert(date, summarize_day(sessions.iter(), &prices, start, end));
            date = add_days(date, 1);
        }
        ledger
    }

    fn share_prices() -> PriceTable {
        fn entry() -> &'static str {
            r#"{"input":1.0,"output":0.0,"cache_read":0.0,"cache_write_5m":0.0,"cache_write_1h":0.0}"#
        }
        PriceTable::from_json(&format!(
            r#"{{"models":{{"claude-opus-5-5":{},"claude-sonnet-5-5":{},"claude-haiku-5-5":{}}},"families":{{"opus":"claude-opus-5-5","sonnet":"claude-sonnet-5-5","haiku":"claude-haiku-5-5"}}}}"#,
            entry(),
            entry(),
            entry()
        ))
        .expect("valid price table")
    }

    fn share_snapshot(sessions: &[Session], now: &str) -> IslandSnapshot {
        build_snapshot(
            sessions,
            &[],
            &share_prices(),
            &[],
            utc(now),
            &tz(0),
            SpeedWindows::default(),
        )
    }

    fn labels(shares: &[Share]) -> Vec<&str> {
        shares.iter().map(|share| share.label.as_str()).collect()
    }

    fn share_sum(shares: &[Share]) -> f64 {
        shares.iter().map(|share| share.usd).sum()
    }

    fn answer(model: &str, message_id: &str, at: DateTime<Utc>, usd: u64) -> OpenCodeAnswer {
        OpenCodeAnswer {
            session_id: "ses_oc".to_string(),
            message_id: message_id.to_string(),
            at,
            completed: Some(at),
            model: model.to_string(),
            usage: usage(dollars(usd)),
            reported_cost: 0.0,
        }
    }

    #[test]
    fn model_shares_split_the_week_money_by_model_and_sum_to_the_totals() {
        let mut session = Session::new(Provider::Claude, "mix".to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:58:00Z"),
                },
                assistant(
                    utc("2026-12-02T09:59:00Z"),
                    "msg_unpriced",
                    "qwen3.8-flash-next",
                    true,
                    dollars(1),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:59:00Z"),
                },
                assistant(utc("2026-12-02T10:00:00Z"), "msg_1", OPUS, true, dollars(1)),
                ClaudeRecord::Prompt {
                    at: utc("2026-11-30T09:59:00Z"),
                },
                assistant(
                    utc("2026-11-30T10:00:00Z"),
                    "msg_2",
                    "claude-sonnet-5-5",
                    true,
                    dollars(1),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-11-27T09:59:00Z"),
                },
                assistant(
                    utc("2026-11-27T10:00:00Z"),
                    "msg_3",
                    "claude-haiku-5-5",
                    true,
                    dollars(1),
                ),
            ],
        );
        let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
        assert_eq!(
            labels(&snapshot.week_models),
            ["opus", "sonnet", "qwen3.8-flash-next"]
        );
        assert!(within(share_sum(&snapshot.week_models), 2.0));
        assert!(
            within(share_sum(&snapshot.week_models), snapshot.week_usd),
            "{:?}",
            snapshot.week_usd
        );
        assert_eq!(
            labels(&snapshot.today_models),
            ["opus", "qwen3.8-flash-next"]
        );
        assert!(within(
            share_sum(&snapshot.today_models),
            snapshot.today_usd
        ));
    }

    #[test]
    fn model_shares_merge_by_short_label_and_order_by_money_then_label() {
        let mut session = Session::new(Provider::Claude, "mixed".to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:59:00Z"),
                },
                assistant(utc("2026-12-02T10:00:00Z"), "msg_1", OPUS, true, dollars(2)),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T09:59:00Z"),
                },
                assistant(
                    utc("2026-12-01T10:00:00Z"),
                    "msg_2",
                    "vendor/claude-opus-5-5-beta",
                    true,
                    dollars(1),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T10:59:00Z"),
                },
                assistant(
                    utc("2026-12-01T11:00:00Z"),
                    "msg_3",
                    "claude-sonnet-5-5",
                    true,
                    dollars(2),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T11:59:00Z"),
                },
                assistant(
                    utc("2026-12-01T12:00:00Z"),
                    "msg_4",
                    "claude-haiku-5-5",
                    true,
                    dollars(3),
                ),
            ],
        );
        let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
        assert_eq!(labels(&snapshot.week_models), ["haiku", "opus", "sonnet"]);
        let usds: Vec<f64> = snapshot.week_models.iter().map(|share| share.usd).collect();
        assert_eq!(usds, vec![3.0, 3.0, 2.0]);
        assert!(within(share_sum(&snapshot.week_models), snapshot.week_usd));
    }

    #[test]
    fn opencode_week_shares_follow_the_model_of_each_answer() {
        let mut session = Session::new(Provider::OpenCode, "ses_oc".to_string());
        session.apply_opencode(&answer(
            "gateway/claude-opus-5-5",
            "m1",
            utc("2026-12-02T10:00:00Z"),
            1,
        ));
        session.apply_opencode(&answer(
            "gateway/claude-sonnet-5-5",
            "m2",
            utc("2026-11-30T10:00:00Z"),
            1,
        ));
        session.apply_opencode(&answer(
            "gateway/claude-haiku-5-5",
            "m3",
            utc("2026-11-27T10:00:00Z"),
            4,
        ));
        let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
        assert_eq!(labels(&snapshot.week_models), ["opus", "sonnet"]);
        assert!(within(share_sum(&snapshot.week_models), snapshot.week_usd));
        assert!(within(snapshot.week_usd, 2.0));
        assert_eq!(labels(&snapshot.today_models), ["opus"]);
    }

    #[test]
    fn week_shares_use_the_answers_money_never_the_agents_session_total() {
        let mut session = Session::new(Provider::OpenCode, "ses_oc".to_string());
        session.apply_opencode(&answer(
            "gateway/claude-opus-5-5",
            "m1",
            utc("2026-12-02T10:00:00Z"),
            1,
        ));
        session.apply_opencode(&answer(
            "gateway/claude-sonnet-5-5",
            "m2",
            utc("2026-11-30T10:00:00Z"),
            1,
        ));
        session.set_totals(Some(SessionTotals {
            model: None,
            reported_cost: 9.0,
        }));
        let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
        assert_eq!(snapshot.rows.len(), 1);
        assert!(
            within(snapshot.rows[0].cost_usd, 9.0),
            "the row must still show the agent's own total, {:?}",
            snapshot.rows[0].cost_usd
        );
        assert!(within(snapshot.week_usd, 2.0));
        assert_eq!(labels(&snapshot.week_models), ["opus", "sonnet"]);
        assert!(within(share_sum(&snapshot.week_models), snapshot.week_usd));
    }

    #[test]
    fn agent_shares_split_both_windows_between_claude_and_opencode() {
        let claude = finished("cl", OPUS, utc("2026-12-02T10:00:00Z"), 2);
        let mut oc = Session::new(Provider::OpenCode, "ses_oc".to_string());
        oc.apply_opencode(&answer(
            "gateway/claude-opus-5-5",
            "m1",
            utc("2026-12-01T10:00:00Z"),
            2,
        ));
        oc.apply_opencode(&answer(
            "gateway/claude-sonnet-5-5",
            "m2",
            utc("2026-12-02T09:00:00Z"),
            1,
        ));
        let snapshot = share_snapshot(&[claude, oc], "2026-12-02T12:00:00Z");
        assert_eq!(labels(&snapshot.week_agents), ["OpenCode", "Claude"]);
        let week_usds: Vec<f64> = snapshot.week_agents.iter().map(|share| share.usd).collect();
        assert_eq!(week_usds, vec![3.0, 2.0]);
        assert!(within(share_sum(&snapshot.week_agents), snapshot.week_usd));
        assert_eq!(labels(&snapshot.today_agents), ["Claude", "OpenCode"]);
        assert!(within(
            share_sum(&snapshot.today_agents),
            snapshot.today_usd
        ));
        assert!(within(snapshot.today_usd, 3.0));
    }

    #[test]
    fn the_month_stays_unknown_until_the_ledger_is_filled() {
        let busy = finished("busy", OPUS, utc("2026-12-02T09:00:00Z"), 3);
        let snapshot = snapshot(&[busy], &[], "2026-12-02T12:00:00Z", 0);
        assert!(within(snapshot.week_usd, 3.0));
        assert_eq!(snapshot.month_usd, None);
        assert!(snapshot.month_models.is_empty());
        assert!(snapshot.month_agents.is_empty());
    }

    fn assistant_full(
        at: DateTime<Utc>,
        message_id: &str,
        model: &str,
        usage: TokenUsage,
    ) -> ClaudeRecord {
        ClaudeRecord::Assistant(AssistantMessage {
            at,
            message_id: message_id.to_string(),
            request_id: Some("req_1".to_string()),
            model: model.to_string(),
            stop_reason: Some("end_turn".to_string()),
            usage,
            speed: Speed::Standard,
        })
    }

    fn tokens(
        input: u64,
        output: u64,
        cache_read: u64,
        write_5m: u64,
        write_1h: u64,
    ) -> TokenUsage {
        TokenUsage {
            input,
            output,
            cache_read,
            cache_write_5m: write_5m,
            cache_write_1h: write_1h,
        }
    }

    fn token_sum(shares: &[Share]) -> u64 {
        shares.iter().map(|share| share.tokens).sum()
    }

    #[test]
    fn token_shares_count_work_tokens_not_cache_reads_and_the_lists_stay_ordered_by_money() {
        let mut session = Session::new(Provider::Claude, "tok".to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:59:00Z"),
                },
                assistant_full(
                    utc("2026-12-02T10:00:00Z"),
                    "msg_opus",
                    OPUS,
                    tokens(500, 0, 1_000_000, 5_000, 5_000),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-01T09:59:00Z"),
                },
                assistant_full(
                    utc("2026-12-01T10:00:00Z"),
                    "msg_sonnet",
                    "claude-sonnet-5-5",
                    tokens(10_000, 0, 0, 0, 0),
                ),
            ],
        );
        let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
        assert_eq!(labels(&snapshot.week_models), ["sonnet", "opus"]);
        let week_tokens: Vec<u64> = snapshot
            .week_models
            .iter()
            .map(|share| share.tokens)
            .collect();
        assert_eq!(week_tokens, vec![10_000, 10_500]);
        assert_eq!(token_sum(&snapshot.week_agents), 20_500);
        assert_eq!(token_sum(&snapshot.today_models), 10_500);
        assert_eq!(token_sum(&snapshot.today_agents), 10_500);
    }

    #[test]
    fn token_shares_keep_a_zero_money_unpriced_model() {
        let mut session = Session::new(Provider::Claude, "mixed".to_string());
        push(
            &mut session,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:58:00Z"),
                },
                assistant(
                    utc("2026-12-02T09:59:00Z"),
                    "msg_free",
                    "qwen3.8-flash-next",
                    true,
                    dollars(1),
                ),
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T09:59:00Z"),
                },
                assistant(
                    utc("2026-12-02T10:00:00Z"),
                    "msg_opus",
                    OPUS,
                    true,
                    dollars(2),
                ),
            ],
        );
        let snapshot = share_snapshot(&[session], "2026-12-02T12:00:00Z");
        assert_eq!(
            labels(&snapshot.week_models),
            ["opus", "qwen3.8-flash-next"]
        );
        assert!(within(snapshot.week_models[0].usd, 2.0));
        assert_eq!(snapshot.week_models[0].tokens, dollars(2));
        assert_eq!(snapshot.week_models[1].usd, 0.0);
        assert_eq!(snapshot.week_models[1].tokens, dollars(1));
        assert_eq!(labels(&snapshot.week_agents), ["Claude"]);
        assert_eq!(snapshot.week_agents[0].tokens, dollars(3));
    }

    #[test]
    fn month_token_shares_follow_stored_ledger_rows_and_memory_days() {
        let sessions = month_sessions();
        let mut snapshot = share_snapshot(&sessions, "2026-12-02T12:00:00Z");
        let mut ledger = full_ledger(&sessions, "2026-12-02T12:00:00Z");
        let stored_day = LedgerDay {
            start: utc("2026-11-24T00:00:00Z"),
            end: utc("2026-11-25T00:00:00Z"),
            rows: vec![LedgerRow {
                provider: Provider::Claude,
                model: OPUS.to_string(),
                speed: Speed::Standard,
                long_context: false,
                tokens: tokens(500, 0, 0, 0, 0),
                unreported: TokenUsage::default(),
                reported_usd: 0.0,
            }],
            claude_absent: false,
        };
        ledger.insert(utc("2026-11-24T12:00:00Z").date_naive(), stored_day);
        fill_month(
            &mut snapshot,
            sessions.iter(),
            &ledger,
            &share_prices(),
            Memory {
                since: utc("2026-11-30T00:00:00Z"),
                whole: true,
            },
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
        );
        let opus = snapshot
            .month_models
            .iter()
            .find(|share| share.label == "opus")
            .expect("opus");
        let sonnet = snapshot
            .month_models
            .iter()
            .find(|share| share.label == "sonnet")
            .expect("sonnet");
        assert_eq!(opus.tokens, 500 + dollars(1));
        assert_eq!(sonnet.tokens, dollars(1));
        assert_eq!(token_sum(&snapshot.month_agents), 500 + dollars(2));
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn below(&mut self, bound: u64) -> u64 {
            self.next() % bound
        }
    }

    const CLAUDE_MODELS: [&str; 6] = [
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "vendor/claude-opus-5-5-beta",
        "qwen3.8-flash-next",
        "<synthetic>",
    ];

    const OPENCODE_MODELS: [&str; 5] = [
        "gateway/claude-opus-5-5",
        "gateway/claude-sonnet-5-5",
        "gateway/qwen3.8-flash-next",
        "openrouter/glm-9",
        "gateway/my-own",
    ];

    fn random_prices() -> PriceTable {
        let entry = r#"{"input":1.0,"output":3.0,"cache_read":0.1,"cache_write_5m":1.25,"cache_write_1h":2.0}"#;
        let mut table = PriceTable::from_json(&format!(
            r#"{{"models":{{"claude-opus-5-5":{entry},"claude-sonnet-5-5":{entry},"claude-haiku-5-5":{entry}}},"families":{{"opus":"claude-opus-5-5","sonnet":"claude-sonnet-5-5","haiku":"claude-haiku-5-5"}}}}"#
        ))
        .expect("valid price table");
        table.set_overrides(BTreeMap::from([
            (
                "gateway/my-own".to_string(),
                ModelPrice {
                    input: 0.7,
                    output: 0.0,
                    cache_read: 0.0,
                    cache_write_5m: 0.0,
                    cache_write_1h: 0.0,
                    long_context: None,
                },
            ),
            (
                "claude-haiku-5-5".to_string(),
                ModelPrice {
                    input: 0.3,
                    output: 0.0,
                    cache_read: 0.0,
                    cache_write_5m: 0.0,
                    cache_write_1h: 0.0,
                    long_context: None,
                },
            ),
        ]));
        table
    }

    fn random_sessions(rng: &mut Rng, now: DateTime<Utc>, count: usize) -> Vec<Session> {
        let span = 10 * 24 * 3600;
        let mut sessions = Vec::new();
        for index in 0..count {
            if rng.below(3) == 0 {
                let id = format!("ses_{index}");
                let mut session = Session::new(Provider::OpenCode, id.clone());
                for answer in 0..(1 + rng.below(12)) {
                    let at = now - TimeDelta::seconds(rng.below(span) as i64);
                    let reported = if rng.below(2) == 0 {
                        0.0
                    } else {
                        rng.below(5000) as f64 / 1000.0
                    };
                    session.apply_opencode(&OpenCodeAnswer {
                        session_id: id.clone(),
                        message_id: format!("m{index}_{answer}"),
                        at,
                        completed: Some(at),
                        model: OPENCODE_MODELS[rng.below(OPENCODE_MODELS.len() as u64) as usize]
                            .to_string(),
                        usage: usage(rng.below(3_000_000)),
                        reported_cost: reported,
                    });
                }
                sessions.push(session);
            } else {
                let mut session = Session::new(Provider::Claude, format!("cl_{index}"));
                for message in 0..(1 + rng.below(12)) {
                    let at = now - TimeDelta::seconds(rng.below(span) as i64);
                    let model = CLAUDE_MODELS[rng.below(CLAUDE_MODELS.len() as u64) as usize];
                    let records = [
                        ClaudeRecord::Prompt {
                            at: at - TimeDelta::seconds(1),
                        },
                        assistant(
                            at,
                            &format!("msg_{index}_{message}"),
                            model,
                            true,
                            rng.below(3_000_000),
                        ),
                    ];
                    if rng.below(4) == 0 {
                        push_subagent(&mut session, "agent-a", records);
                    } else {
                        push(&mut session, records);
                    }
                }
                sessions.push(session);
            }
        }
        sessions
    }

    fn assert_shares_well_formed(shares: &[Share], expected: f64, what: &str) {
        let sum = share_sum(shares);
        assert!(
            (sum - expected).abs() <= 1e-9,
            "{what}: shares sum {sum} != total {expected}, diff {}",
            sum - expected
        );
        let seen: BTreeSet<&str> = shares.iter().map(|share| share.label.as_str()).collect();
        assert_eq!(seen.len(), shares.len(), "{what}: duplicate labels");
        for pair in shares.windows(2) {
            assert!(
                pair[0].usd > pair[1].usd
                    || (pair[0].usd == pair[1].usd && pair[0].label < pair[1].label),
                "{what}: order {pair:?}"
            );
        }
        assert!(
            shares
                .iter()
                .all(|share| share.usd > 0.0 || share.tokens > 0),
            "{what}: zero"
        );
    }

    #[test]
    fn random_session_sets_keep_shares_and_totals_in_both_windows() {
        let prices = random_prices();
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for round in 0..300 {
            let hours = (rng.below(27) as i32) - 12;
            let now =
                utc("2026-12-02T12:00:00Z") + TimeDelta::minutes(rng.below(7 * 24 * 60) as i64);
            let count = 1 + rng.below(25) as usize;
            let sessions = random_sessions(&mut rng, now, count);
            let snapshot = build_snapshot(
                &sessions,
                &[],
                &prices,
                &[],
                now,
                &tz(hours),
                SpeedWindows::default(),
            );
            let what = format!("round {round}");
            assert_shares_well_formed(
                &snapshot.week_models,
                snapshot.week_usd,
                &format!("{what} week models"),
            );
            assert_shares_well_formed(
                &snapshot.week_agents,
                snapshot.week_usd,
                &format!("{what} week agents"),
            );
            assert_shares_well_formed(
                &snapshot.today_models,
                snapshot.today_usd,
                &format!("{what} today models"),
            );
            assert_shares_well_formed(
                &snapshot.today_agents,
                snapshot.today_usd,
                &format!("{what} today agents"),
            );
        }
    }

    #[test]
    fn a_message_exactly_at_the_week_and_day_start_is_counted() {
        let at_week_start = finished("cl", OPUS, utc("2026-11-30T00:00:00Z"), 2);
        let at_day_start = finished("cl2", OPUS, utc("2026-12-02T00:00:00Z"), 1);
        let snapshot = build_snapshot(
            &[at_week_start, at_day_start],
            &[],
            &random_prices(),
            &[],
            utc("2026-12-02T12:00:00Z"),
            &tz(0),
            SpeedWindows::default(),
        );
        assert!(
            (snapshot.week_usd - 3.0).abs() < 1e-9,
            "{}",
            snapshot.week_usd
        );
        assert_shares_well_formed(&snapshot.week_models, snapshot.week_usd, "week");
        assert_shares_well_formed(&snapshot.today_models, snapshot.today_usd, "today");
    }

    #[test]
    fn claude_and_opencode_labels_merge_by_short_name() {
        let now = utc("2026-12-02T12:00:00Z");
        let claude = finished("cl", "qwen3.8-flash-next", utc("2026-12-02T10:00:00Z"), 0);
        let mut oc = Session::new(Provider::OpenCode, "ses_x".to_string());
        oc.apply_opencode(&OpenCodeAnswer {
            session_id: "ses_x".to_string(),
            message_id: "m1".to_string(),
            at: utc("2026-12-02T09:00:00Z"),
            completed: Some(utc("2026-12-02T09:00:00Z")),
            model: "gateway/qwen3.8-flash-next".to_string(),
            usage: usage(1),
            reported_cost: 2.0,
        });
        oc.apply_opencode(&OpenCodeAnswer {
            session_id: "ses_x".to_string(),
            message_id: "m2".to_string(),
            at: utc("2026-12-02T09:30:00Z"),
            completed: Some(utc("2026-12-02T09:30:00Z")),
            model: "gateway/claude-opus-5-5".to_string(),
            usage: usage(dollars(1)),
            reported_cost: 0.0,
        });
        let mut cl2 = finished("cl2", OPUS, utc("2026-12-02T08:00:00Z"), 3);
        push(
            &mut cl2,
            [
                ClaudeRecord::Prompt {
                    at: utc("2026-12-02T08:30:00Z"),
                },
                assistant(
                    utc("2026-12-02T08:31:00Z"),
                    "msg_q",
                    "qwen3.8-flash-next",
                    true,
                    dollars(5),
                ),
            ],
        );
        let snapshot = build_snapshot(
            &[claude, oc, cl2],
            &[],
            &random_prices(),
            &[],
            now,
            &tz(0),
            SpeedWindows::default(),
        );
        let labelled: Vec<(&str, f64)> = snapshot
            .week_models
            .iter()
            .map(|share| (share.label.as_str(), share.usd))
            .collect();
        assert_eq!(labelled, vec![("opus", 4.0), ("qwen3.8-flash-next", 2.0)]);
    }
}
