use std::collections::BTreeSet;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_core::agent::{AgentSpec, HistoryRequest};
use magic_island_core::ledger::{DayTotals, LedgerDay, day_bounds};
use magic_island_core::pricing::PriceTable;

mod lifecycle;

pub(super) fn collect_backfill_days<Tz: TimeZone>(
    specs: &[Arc<dyn AgentSpec>],
    prices: &PriceTable,
    tz: &Tz,
    since: DateTime<Utc>,
    dates: &[NaiveDate],
) -> Vec<(NaiveDate, LedgerDay)> {
    let mut totals: Vec<(NaiveDate, DayTotals)> = dates
        .iter()
        .map(|date| {
            let (start, end) = day_bounds(*date, tz);
            (*date, DayTotals::new(start, end))
        })
        .collect();
    let mut absent = BTreeSet::new();
    for spec in specs {
        let outcome = spec
            .history(HistoryRequest { since, cover: None })
            .and_then(|mut history| {
                history.walk.visit_all(&mut |session| {
                    for (_, day) in &mut totals {
                        day.add(std::iter::once(session), prices);
                    }
                })?;
                Ok(history.absent)
            });
        match outcome {
            Ok(is_absent) => {
                if is_absent {
                    absent.insert(spec.provider());
                }
            }
            Err(error) => {
                log_line!("ledger backfill: {error}");
                return Vec::new();
            }
        }
    }
    let mut days = Vec::with_capacity(totals.len());
    for (date, day_totals) in totals {
        let mut day = day_totals.finish();
        day.absent = absent.clone();
        days.push((date, day));
    }
    days
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{TempRoot, assistant, claude_specs};
    use magic_island_core::session::Provider;

    const OPUS: &str = "claude-opus-5-5";
    const DAY_START: &str = "2026-11-30T10:00:00.000Z";

    fn since() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-11-29T00:00:00Z")
            .expect("valid timestamp")
            .with_timezone(&Utc)
    }

    fn dates() -> [NaiveDate; 2] {
        [
            NaiveDate::from_ymd_opt(2026, 11, 30).expect("valid date"),
            NaiveDate::from_ymd_opt(2026, 12, 1).expect("valid date"),
        ]
    }

    fn backfill(root: &TempRoot) -> Vec<(NaiveDate, LedgerDay)> {
        collect_backfill_days(
            &claude_specs(&root.path),
            &PriceTable::embedded(),
            &Utc,
            since(),
            &dates(),
        )
    }

    #[test]
    fn a_response_copied_into_a_second_project_folder_is_counted_once() {
        let root = TempRoot::new("backfill-shared-response");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p2/s2.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        let days = backfill(&root);
        assert_eq!(days[0].1.rows.len(), 1);
        assert_eq!(days[0].1.rows[0].tokens.input, 1000);
    }

    #[test]
    fn a_subagent_answer_counts_in_its_session_day() {
        let root = TempRoot::new("backfill-subagent");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p1/s1/subagents/a.jsonl",
            &assistant(DAY_START, "msg_2", OPUS, "end_turn", 2000, 0),
            None,
        );
        let days = backfill(&root);
        assert_eq!(days[0].1.rows.len(), 1);
        assert_eq!(days[0].1.rows[0].tokens.input, 3000);
    }

    #[test]
    fn two_sessions_with_one_model_on_a_day_give_a_row_each() {
        let root = TempRoot::new("backfill-row-each");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p2/s2.jsonl",
            &assistant(DAY_START, "msg_2", OPUS, "end_turn", 2000, 0),
            None,
        );
        let days = backfill(&root);
        let keyed: Vec<(&str, u64)> = days[0]
            .1
            .rows
            .iter()
            .map(|row| (row.session.as_str(), row.tokens.input))
            .collect();
        assert_eq!(keyed, vec![("s1", 1000), ("s2", 2000)]);
        assert_eq!(days[0].1.rows[0].unreported.input, 1000);
    }

    #[test]
    fn the_backfilled_day_lists_each_session_in_its_table() {
        let root = TempRoot::new("backfill-session-table");
        root.write(
            "p1/s1.jsonl",
            &assistant(DAY_START, "msg_1", OPUS, "end_turn", 1000, 0),
            None,
        );
        root.write(
            "p2/s2.jsonl",
            &assistant(DAY_START, "msg_2", OPUS, "end_turn", 2000, 0),
            None,
        );
        let days = backfill(&root);
        let ids: Vec<&str> = days[0]
            .1
            .sessions
            .iter()
            .map(|session| session.id.as_str())
            .collect();
        assert_eq!(ids, vec!["s1", "s2"]);
        assert!(days[1].1.sessions.is_empty());
    }

    #[test]
    fn without_a_claude_logs_folder_every_day_is_claude_absent_and_empty() {
        let root = TempRoot::missing("backfill-no-logs");
        let days = backfill(&root);
        assert_eq!(days.len(), 2);
        for (_, day) in &days {
            assert!(day.is_absent(Provider::Claude));
            assert!(day.rows.is_empty());
        }
    }
}

#[cfg(test)]
mod copies;
