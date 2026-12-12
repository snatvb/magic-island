use crate::fixtures::{
    assert_shares_well_formed, assistant, push, push_subagent, random_prices, tz, usage, utc,
};
use crate::*;
use chrono::TimeDelta;
use magic_island_domain::session::script::reported_events;
use magic_island_domain::session::script::{Script, Step};
use magic_island_domain::session::{AnswerRecord, Lane};
use magic_island_pricing::Speed;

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

fn random_sessions(rng: &mut Rng, now: DateTime<Utc>, count: usize) -> Vec<Session> {
    let span = 10 * 24 * 3600;
    let mut sessions = Vec::new();
    for index in 0..count {
        if rng.below(3) == 0 {
            let id = format!("ses_{index}");
            let mut session = Session::new(Provider::OpenCode, id);
            for answer in 0..(1 + rng.below(12)) {
                let at = now - TimeDelta::seconds(rng.below(span) as i64);
                let reported = if rng.below(2) == 0 {
                    0.0
                } else {
                    rng.below(5000) as f64 / 1000.0
                };
                session.apply_events(reported_events(
                    AnswerRecord {
                        lane: Lane::Main,
                        key: format!("m{index}_{answer}"),
                        at,
                        model: OPENCODE_MODELS[rng.below(OPENCODE_MODELS.len() as u64) as usize]
                            .to_string(),
                        speed: Speed::Standard,
                        usage: usage(rng.below(3_000_000)),
                        reported_cost: Some(reported).filter(|cost| *cost > 0.0),
                        started: Some(at),
                        completed: Some(at),
                    },
                    None,
                ));
            }
            sessions.push(session);
        } else {
            let mut session = Session::new(Provider::Claude, format!("cl_{index}"));
            let mut session_script = Script::default();
            for message in 0..(1 + rng.below(12)) {
                let at = now - TimeDelta::seconds(rng.below(span) as i64);
                let model = CLAUDE_MODELS[rng.below(CLAUDE_MODELS.len() as u64) as usize];
                let records = [
                    Step::Prompt {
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
                    push_subagent(&mut session, &mut session_script, "agent-a", records);
                } else {
                    push(&mut session, &mut session_script, records);
                }
            }
            sessions.push(session);
        }
    }
    sessions
}

#[test]
fn random_session_sets_keep_shares_and_totals_in_both_windows() {
    let prices = random_prices();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for round in 0..300 {
        let hours = (rng.below(27) as i32) - 12;
        let now = utc("2026-12-02T12:00:00Z") + TimeDelta::minutes(rng.below(7 * 24 * 60) as i64);
        let count = 1 + rng.below(25) as usize;
        let sessions = random_sessions(&mut rng, now, count);
        let snapshot = build_snapshot(
            &sessions,
            SnapshotInput {
                links: &[],
                prices: &prices,
                limits: SnapshotLimits::default(),
                now,
                tz: &tz(hours),
                windows: SpeedWindows::default(),
                period: Period::default(),
                ledger: None,
                memory: Memory::empty(),
                cache_reads: CacheReads::default(),
            },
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
