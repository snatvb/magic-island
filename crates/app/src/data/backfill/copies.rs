use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::*;
use crate::data::tests::{TempRoot, assistant, claude_specs};
use magic_island_agent_claude::scan::{StreamPaths, cold_scan_files, group_by_stream};
use magic_island_agent_claude::store::SessionStore;
use magic_island_core::ledger::{LedgerRow, summarize_day};

const MODELS: [&str; 3] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];
const DAYS: u64 = 10;
const SESSIONS: usize = 200;

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn since() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-20T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

fn dates() -> Vec<NaiveDate> {
    (0..DAYS)
        .map(|day| NaiveDate::from_ymd_opt(2026, 11, 20 + day as u32).unwrap())
        .collect()
}

fn stamp(day: u64, second: u64) -> String {
    let at =
        since() + chrono::Duration::days(day as i64) + chrono::Duration::seconds(second as i64);
    at.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

struct Line {
    day: u64,
    second: u64,
    id: String,
    model: &'static str,
    input: u64,
    output: u64,
}

impl Line {
    fn offset(&self) -> u64 {
        self.day * 86_400 + self.second
    }

    fn text(&self) -> String {
        assistant(
            &stamp(self.day, self.second),
            &self.id,
            self.model,
            "end_turn",
            self.input,
            self.output,
        )
    }
}

enum Copy {
    Identical,
    LaterDayMoreOutput,
}

fn fixture(name: &str, copy: Copy, seed: u64) -> TempRoot {
    let root = TempRoot::new(name);
    let mut rng = Lcg(seed);
    let mut files: Vec<(String, Vec<Line>)> = Vec::new();
    for session in 0..SESSIONS {
        let project = session % 20;
        let main_lines = (0..3 + rng.below(18))
            .map(|index| Line {
                day: rng.below(DAYS),
                second: rng.below(86_000),
                id: format!("m{session}_{index}"),
                model: MODELS[rng.below(3) as usize],
                input: 1 + rng.below(50_000),
                output: rng.below(5_000),
            })
            .collect();
        files.push((format!("p{project}/s{session}.jsonl"), main_lines));
        if rng.below(10) < 3 {
            let sub_lines = (0..1 + rng.below(8))
                .map(|index| Line {
                    day: rng.below(DAYS),
                    second: rng.below(86_000),
                    id: format!("a{session}_{index}"),
                    model: MODELS[rng.below(3) as usize],
                    input: 1 + rng.below(50_000),
                    output: rng.below(5_000),
                })
                .collect();
            files.push((
                format!("p{project}/s{session}/subagents/agent-{session}.jsonl"),
                sub_lines,
            ));
        }
    }
    let file_count = files.len() as u64;
    for target in 0..files.len() {
        if rng.below(10) >= 3 {
            continue;
        }
        let source = rng.below(file_count) as usize;
        if source == target || files[source].1.is_empty() {
            continue;
        }
        let picked = rng.below(files[source].1.len() as u64) as usize;
        let original = &files[source].1[picked];
        let copied = match copy {
            Copy::Identical => Line {
                day: original.day,
                second: original.second,
                id: original.id.clone(),
                model: original.model,
                input: original.input,
                output: original.output,
            },
            Copy::LaterDayMoreOutput => Line {
                day: (original.day + 1).min(DAYS - 1),
                second: original.second,
                id: original.id.clone(),
                model: original.model,
                input: original.input,
                output: original.output + 100,
            },
        };
        files[target].1.push(copied);
    }
    for (relative, lines) in &files {
        let text: Vec<String> = lines.iter().map(Line::text).collect();
        let latest = lines
            .iter()
            .map(Line::offset)
            .max()
            .expect("a file has lines");
        let modified = SystemTime::from(since()) + Duration::from_secs(60 + latest);
        root.write(relative, &text.join("\n"), Some(modified));
    }
    root
}

struct Unit {
    newest: SystemTime,
    first: PathBuf,
    paths: Vec<PathBuf>,
}

fn unit(group: StreamPaths, modified_by_path: &HashMap<PathBuf, SystemTime>) -> Unit {
    let newest = group.paths.iter().map(|path| modified_by_path[path]).max();
    let first = group.paths.iter().min().cloned();
    Unit {
        newest: newest.unwrap(),
        first: first.unwrap(),
        paths: group.paths,
    }
}

fn newest_first_paths(root: &Path) -> Vec<PathBuf> {
    let files = cold_scan_files(root, SystemTime::from(since())).unwrap();
    let modified_by_path: HashMap<PathBuf, SystemTime> = files
        .iter()
        .map(|file| (file.path.clone(), file.modified))
        .collect();
    let paths = files.iter().map(|file| file.path.clone()).collect();
    let mut units: Vec<Unit> = group_by_stream(root, paths)
        .into_iter()
        .map(|group| unit(group, &modified_by_path))
        .collect();
    units.sort_by(|a, b| b.newest.cmp(&a.newest).then_with(|| a.first.cmp(&b.first)));
    units.into_iter().flat_map(|unit| unit.paths).collect()
}

fn oracle(root: &Path, prices: &PriceTable) -> Vec<(NaiveDate, LedgerDay)> {
    let mut store = SessionStore::new(root.to_path_buf(), Vec::new());
    for path in newest_first_paths(root) {
        store.ingest(&path).unwrap();
    }
    dates()
        .iter()
        .map(|date| {
            let (start, end) = day_bounds(*date, &Utc);
            (*date, summarize_day(store.sessions(), prices, start, end))
        })
        .collect()
}

fn rows_differ(old: &[LedgerRow], new: &[LedgerRow]) -> bool {
    if old.len() != new.len() {
        return true;
    }
    old.iter().zip(new).any(|(a, b)| {
        a.model != b.model
            || a.tokens != b.tokens
            || a.unreported != b.unreported
            || (a.reported_usd - b.reported_usd).abs() > 1e-9
    })
}

fn disagreements(copy: Copy, seed: u64, name: &str) -> (usize, String) {
    let root = fixture(name, copy, seed);
    let prices = PriceTable::embedded();
    let old = oracle(&root.path, &prices);
    let new = collect_backfill_days(&claude_specs(&root.path), &prices, &Utc, &dates());
    assert_eq!(old.len(), new.len());
    let mut report = String::new();
    let mut count = 0;
    for ((date, old_day), (_, new_day)) in old.iter().zip(&new) {
        if rows_differ(&old_day.rows, &new_day.rows) {
            count += 1;
            let old_out: u64 = old_day.rows.iter().map(|row| row.tokens.output).sum();
            let new_out: u64 = new_day.rows.iter().map(|row| row.tokens.output).sum();
            report.push_str(&format!("{date}: output old {old_out} new {new_out}; "));
        }
    }
    (count, report)
}

#[test]
fn backfill_matches_the_old_algorithm_when_copies_are_identical() {
    let mut total = 0;
    for seed in 1..=5 {
        let (count, report) =
            disagreements(Copy::Identical, seed, &format!("backfill-identical-{seed}"));
        eprintln!("identical seed {seed}: {count} of {DAYS} days differ {report}");
        total += count;
    }
    assert_eq!(total, 0);
}

#[test]
fn backfill_matches_the_old_algorithm_when_copies_differ() {
    let mut total = 0;
    for seed in 1..=5 {
        let (count, report) = disagreements(
            Copy::LaterDayMoreOutput,
            seed,
            &format!("backfill-differ-{seed}"),
        );
        eprintln!("differ seed {seed}: {count} of {DAYS} days differ {report}");
        total += count;
    }
    assert_eq!(total, 0, "{total} day totals of {} differ", 5 * DAYS);
}
