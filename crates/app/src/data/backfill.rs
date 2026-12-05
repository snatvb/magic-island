use std::io;
use std::path::Path;
use std::time::SystemTime;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};

use magic_island_core::ledger::{LedgerDay, day_bounds, summarize_day};
use magic_island_core::opencode::OpenCodeStore;
use magic_island_core::pricing::PriceTable;
use magic_island_core::scan::cold_scan_paths;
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
            eprintln!("ledger backfill: {error}");
            return Vec::new();
        }
    };
    for path in &paths {
        if let Err(error) = store.ingest(path)
            && error.kind() != io::ErrorKind::NotFound
        {
            eprintln!("ledger backfill: {error}");
            return Vec::new();
        }
    }
    let mut opencode = OpenCodeStore::default();
    if let Some(db) = db.filter(|db| db.is_file()) {
        match OpenCodeReader::new(db.to_path_buf(), since).read_week(since) {
            Ok(rows) => {
                for row in rows.sessions {
                    opencode.apply_session(row);
                }
                for row in rows.answers {
                    opencode.apply_answer(row);
                }
            }
            Err(error) => {
                eprintln!("ledger backfill: {error}");
                return Vec::new();
            }
        }
    }
    dates
        .iter()
        .map(|date| {
            let (start, end) = day_bounds(*date, tz);
            let sessions = store.sessions().chain(opencode.sessions());
            let mut day = summarize_day(sessions, prices, start, end);
            day.claude_absent = claude_absent;
            (*date, day)
        })
        .collect()
}
