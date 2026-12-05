use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_core::ledger::{DayTotals, LedgerDay, day_bounds};
use magic_island_core::opencode::OpenCodeStore;
use magic_island_core::pricing::PriceTable;
use magic_island_core::scan::{cold_scan_paths, group_by_stream};
use magic_island_core::store::SessionStore;

use crate::opencode_source::OpenCodeReader;

pub(super) fn collect_backfill_days<Tz: TimeZone>(
    root: &Path,
    filters: &[String],
    db: Option<&Path>,
    prices: &PriceTable,
    tz: &Tz,
    since: DateTime<Utc>,
    dates: &[NaiveDate],
) -> Vec<(NaiveDate, LedgerDay)> {
    let mut store = SessionStore::new(root.to_path_buf(), filters.to_vec());
    let mut claude_absent = false;
    let paths = match cold_scan_paths(root, SystemTime::from(since)) {
        Ok(paths) => paths,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            claude_absent = true;
            Vec::new()
        }
        Err(error) => {
            log_line!("ledger backfill: {error}");
            return Vec::new();
        }
    };
    let mut totals: Vec<(NaiveDate, DayTotals)> = dates
        .iter()
        .map(|date| {
            let (start, end) = day_bounds(*date, tz);
            (*date, DayTotals::new(start, end))
        })
        .collect();
    for group in group_by_stream(root, paths) {
        if let Err(error) = ingest_stream(&mut store, &group.paths) {
            log_line!("ledger backfill: {error}");
            return Vec::new();
        }
        if let Some(session) = store.take_session(&group.session_id) {
            for (_, day) in &mut totals {
                day.add(std::iter::once(&session), prices);
            }
        }
    }
    let mut opencode = OpenCodeStore::default();
    if let Some(db) = db.filter(|db| db.is_file()) {
        match OpenCodeReader::new(db.to_path_buf(), since).read_since(since) {
            Ok(rows) => {
                for row in rows.sessions {
                    opencode.apply_session(row);
                }
                for row in rows.answers {
                    opencode.apply_answer(row);
                }
            }
            Err(error) => {
                log_line!("ledger backfill: {error}");
                return Vec::new();
            }
        }
    }
    let mut days = Vec::with_capacity(totals.len());
    for (date, mut day_totals) in totals {
        day_totals.add(opencode.sessions(), prices);
        let mut day = day_totals.finish();
        day.claude_absent = claude_absent;
        days.push((date, day));
    }
    days
}

fn ingest_stream(store: &mut SessionStore, paths: &[PathBuf]) -> io::Result<()> {
    for path in paths {
        if let Err(error) = store.ingest(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::tests::{TempRoot, assistant};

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
            &root.path,
            &[],
            None,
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
            assert!(day.claude_absent);
            assert!(day.rows.is_empty());
        }
    }
}

#[cfg(test)]
mod copies;
