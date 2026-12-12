use std::collections::{BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::store::{LogFile, classify_path};
use magic_island_domain::session::Lane;
use magic_island_tail::files::{self, ModifiedFile};

pub fn cold_scan_files(root: &Path, modified_since: SystemTime) -> io::Result<Vec<ModifiedFile>> {
    files::modified_since(root, modified_since, "jsonl")
}

pub fn cold_scan_paths(root: &Path, modified_since: SystemTime) -> io::Result<Vec<PathBuf>> {
    let files = cold_scan_files(root, modified_since)?;
    let (mains, others): (Vec<_>, Vec<_>) = files
        .into_iter()
        .partition(|file| is_main_session(root, &file.path));
    Ok(mains
        .into_iter()
        .chain(others)
        .map(|file| file.path)
        .collect())
}

fn is_main_session(root: &Path, path: &Path) -> bool {
    matches!(
        classify_path(root, path, &[]),
        LogFile::Session {
            stream: Lane::Main,
            ..
        }
    )
}

pub fn ingest_order(root: &Path, paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut mains: BTreeSet<PathBuf> = BTreeSet::new();
    let mut others: BTreeSet<PathBuf> = BTreeSet::new();
    for path in paths {
        if is_main_session(root, &path) {
            mains.insert(path);
        } else {
            others.insert(path);
        }
    }
    mains.into_iter().chain(others).collect()
}

pub struct StreamPaths {
    pub session_id: String,
    pub paths: Vec<PathBuf>,
}

pub fn group_by_stream(root: &Path, paths: Vec<PathBuf>) -> Vec<StreamPaths> {
    let mut groups: Vec<StreamPaths> = Vec::new();
    let mut position_by_stream: HashMap<(String, Lane), usize> = HashMap::new();
    for path in paths {
        let LogFile::Session {
            session_id, stream, ..
        } = classify_path(root, &path, &[])
        else {
            continue;
        };
        let position = match position_by_stream.get(&(session_id.clone(), stream.clone())) {
            Some(position) => *position,
            None => {
                position_by_stream.insert((session_id.clone(), stream), groups.len());
                groups.push(StreamPaths {
                    session_id,
                    paths: Vec::new(),
                });
                groups.len() - 1
            }
        };
        groups[position].paths.push(path);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    struct TempRoot {
        path: PathBuf,
    }

    impl TempRoot {
        fn new(name: &str) -> TempRoot {
            let path = std::env::temp_dir()
                .join(format!("magic-island-scan-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempRoot { path }
        }

        fn write(&self, relative: &str, modified: SystemTime) -> PathBuf {
            let path = self.path.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, "{}\n").unwrap();
            let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
            file.set_modified(modified).unwrap();
            path
        }

        fn scan(&self, since: SystemTime) -> io::Result<Vec<PathBuf>> {
            cold_scan_paths(&self.path, since)
        }

        fn relative(&self, paths: &[PathBuf]) -> Vec<String> {
            paths
                .iter()
                .map(|path| {
                    path.strip_prefix(&self.path)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect()
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn at(offset_seconds: i64) -> SystemTime {
        let base = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        if offset_seconds < 0 {
            base - Duration::from_secs((-offset_seconds) as u64)
        } else {
            base + Duration::from_secs(offset_seconds as u64)
        }
    }

    fn times(offsets: &[i64]) -> Vec<SystemTime> {
        offsets.iter().map(|offset| at(*offset)).collect()
    }

    fn written(root: &TempRoot, files: &[(&str, i64)]) {
        let times = times(&files.iter().map(|(_, offset)| *offset).collect::<Vec<_>>());
        for ((relative, _), modified) in files.iter().zip(times) {
            root.write(relative, modified);
        }
    }

    #[test]
    fn a_main_file_comes_before_the_older_subagent_of_its_session() {
        let root = TempRoot::new("main-before-subagent");
        written(&root, &[("p/s1.jsonl", 2), ("p/s1/subagents/x.jsonl", 1)]);
        assert_eq!(
            root.relative(&root.scan(at(0)).unwrap()),
            ["p/s1.jsonl", "p/s1/subagents/x.jsonl"]
        );
    }

    #[test]
    fn main_files_are_ordered_by_modification_time() {
        let root = TempRoot::new("mtime-order");
        written(&root, &[("p/s1.jsonl", 2), ("q/s2.jsonl", 1)]);
        assert_eq!(
            root.relative(&root.scan(at(0)).unwrap()),
            ["q/s2.jsonl", "p/s1.jsonl"]
        );
    }

    #[test]
    fn equal_modification_times_break_ties_by_path() {
        let root = TempRoot::new("path-tie");
        written(&root, &[("p/b.jsonl", 5), ("p/a.jsonl", 5)]);
        assert_eq!(
            root.relative(&root.scan(at(0)).unwrap()),
            ["p/a.jsonl", "p/b.jsonl"]
        );
    }

    #[test]
    fn equal_modification_times_break_ties_by_path_across_folders() {
        let root = TempRoot::new("path-tie-folders");
        written(&root, &[("p/z.jsonl", 5), ("q/a.jsonl", 5)]);
        assert_eq!(
            root.relative(&root.scan(at(0)).unwrap()),
            ["p/z.jsonl", "q/a.jsonl"]
        );
    }

    #[test]
    fn subagent_files_follow_their_main_file_and_keep_their_own_order() {
        let root = TempRoot::new("subagent-order");
        written(
            &root,
            &[
                ("p/s1/subagents/y.jsonl", 1),
                ("p/s1/subagents/x.jsonl", 2),
                ("p/s1.jsonl", 3),
            ],
        );
        assert_eq!(
            root.relative(&root.scan(at(0)).unwrap()),
            [
                "p/s1.jsonl",
                "p/s1/subagents/y.jsonl",
                "p/s1/subagents/x.jsonl"
            ]
        );
    }

    fn order(names: &[&str]) -> Vec<String> {
        let root = PathBuf::from("R");
        let paths: Vec<PathBuf> = names.iter().map(|name| root.join(name)).collect();
        ingest_order(&root, paths)
            .into_iter()
            .map(|path| {
                path.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn a_main_file_comes_before_its_subagent_even_when_listed_second() {
        assert_eq!(
            order(&["p/s1/subagents/x.jsonl", "p/s1.jsonl"]),
            ["p/s1.jsonl", "p/s1/subagents/x.jsonl"]
        );
    }

    #[test]
    fn main_files_are_ordered_by_path() {
        assert_eq!(
            order(&["q/b.jsonl", "p/a.jsonl"]),
            ["p/a.jsonl", "q/b.jsonl"]
        );
    }

    #[test]
    fn a_repeated_path_appears_once() {
        assert_eq!(
            order(&["p/a.jsonl", "p/a.jsonl", "p/a.jsonl"]),
            ["p/a.jsonl"]
        );
    }

    #[test]
    fn subagent_files_are_ordered_by_path_between_themselves() {
        assert_eq!(
            order(&["p/s1/subagents/y.jsonl", "p/s1/subagents/x.jsonl"]),
            ["p/s1/subagents/x.jsonl", "p/s1/subagents/y.jsonl"]
        );
    }

    #[test]
    fn a_path_that_is_not_a_log_comes_after_every_log() {
        assert_eq!(
            order(&["other/place/notes.jsonl", "p/a.jsonl"]),
            ["p/a.jsonl", "other/place/notes.jsonl"]
        );
    }

    #[test]
    fn no_paths_gives_no_paths() {
        assert!(order(&[]).is_empty());
    }

    fn grouped(names: &[&str]) -> Vec<(String, Vec<String>)> {
        let root = PathBuf::from("R");
        let paths: Vec<PathBuf> = names.iter().map(|name| root.join(name)).collect();
        group_by_stream(&root, paths)
            .into_iter()
            .map(|group| {
                let relative = group
                    .paths
                    .iter()
                    .map(|path| {
                        path.strip_prefix(&root)
                            .unwrap()
                            .to_string_lossy()
                            .replace('\\', "/")
                    })
                    .collect();
                (group.session_id, relative)
            })
            .collect()
    }

    fn group(session_id: &str, paths: &[&str]) -> (String, Vec<String>) {
        (
            session_id.to_string(),
            paths.iter().map(|path| path.to_string()).collect(),
        )
    }

    #[test]
    fn each_stream_is_its_own_group_ordered_by_first_appearance() {
        assert_eq!(
            grouped(&[
                "p/s2.jsonl",
                "p/s1.jsonl",
                "p/s1/subagents/a.jsonl",
                "p/s2/subagents/b.jsonl",
                "p/s1/subagents/c.jsonl",
            ]),
            [
                group("s2", &["p/s2.jsonl"]),
                group("s1", &["p/s1.jsonl"]),
                group("s1", &["p/s1/subagents/a.jsonl"]),
                group("s2", &["p/s2/subagents/b.jsonl"]),
                group("s1", &["p/s1/subagents/c.jsonl"]),
            ]
        );
    }

    #[test]
    fn paths_that_are_not_session_logs_are_dropped() {
        assert_eq!(
            grouped(&[
                "other/place/notes.jsonl",
                "p/s1/subagents/a.meta.json",
                "p/s1.jsonl",
            ]),
            [group("s1", &["p/s1.jsonl"])]
        );
    }
}
