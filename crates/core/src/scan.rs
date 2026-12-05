use std::collections::{BTreeSet, HashMap};
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::session::Stream;
use crate::store::{LogFile, classify_path};

pub fn cold_scan_paths(root: &Path, modified_since: SystemTime) -> io::Result<Vec<PathBuf>> {
    let mut directories = vec![root.to_path_buf()];
    let mut mains: Vec<(SystemTime, PathBuf)> = Vec::new();
    let mut others: Vec<(SystemTime, PathBuf)> = Vec::new();

    while let Some(directory) = directories.pop() {
        let entries = match std::fs::read_dir(&directory) {
            Ok(entries) => entries,
            Err(error) => {
                if directory == root {
                    return Err(error);
                }
                continue;
            }
        };
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                directories.push(path);
                continue;
            }
            if path.extension() != Some(OsStr::new("jsonl")) {
                continue;
            }
            let Ok(modified) = entry.metadata().and_then(|meta| meta.modified()) else {
                continue;
            };
            if modified < modified_since {
                continue;
            }
            let is_main = matches!(
                classify_path(root, &path, &[]),
                LogFile::Session {
                    stream: Stream::Main,
                    ..
                }
            );
            if is_main {
                mains.push((modified, path));
            } else {
                others.push((modified, path));
            }
        }
    }

    for group in [&mut mains, &mut others] {
        group.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    }
    Ok(mains
        .into_iter()
        .chain(others)
        .map(|(_, path)| path)
        .collect())
}

pub fn ingest_order(root: &Path, paths: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut mains: BTreeSet<PathBuf> = BTreeSet::new();
    let mut others: BTreeSet<PathBuf> = BTreeSet::new();
    for path in paths {
        if matches!(
            classify_path(root, &path, &[]),
            LogFile::Session {
                stream: Stream::Main,
                ..
            }
        ) {
            mains.insert(path);
        } else {
            others.insert(path);
        }
    }
    mains.into_iter().chain(others).collect()
}

pub struct SessionPaths {
    pub session_id: String,
    pub paths: Vec<PathBuf>,
}

struct SessionGroup {
    session_id: String,
    mains: Vec<PathBuf>,
    others: Vec<PathBuf>,
}

impl SessionGroup {
    fn finish(self) -> SessionPaths {
        SessionPaths {
            session_id: self.session_id,
            paths: self.mains.into_iter().chain(self.others).collect(),
        }
    }
}

pub fn group_by_session(root: &Path, paths: Vec<PathBuf>) -> Vec<SessionPaths> {
    let mut groups: Vec<SessionGroup> = Vec::new();
    let mut position_by_session: HashMap<String, usize> = HashMap::new();
    for path in paths {
        let LogFile::Session {
            session_id, stream, ..
        } = classify_path(root, &path, &[])
        else {
            continue;
        };
        let position = match position_by_session.get(&session_id) {
            Some(position) => *position,
            None => {
                position_by_session.insert(session_id.clone(), groups.len());
                groups.push(SessionGroup {
                    session_id,
                    mains: Vec::new(),
                    others: Vec::new(),
                });
                groups.len() - 1
            }
        };
        let group = &mut groups[position];
        match stream {
            Stream::Main => group.mains.push(path),
            Stream::Subagent(_) => group.others.push(path),
        }
    }
    groups.into_iter().map(SessionGroup::finish).collect()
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
    fn a_file_modified_exactly_at_the_boundary_is_included() {
        let root = TempRoot::new("boundary");
        written(&root, &[("p/a.jsonl", 0)]);
        assert_eq!(root.relative(&root.scan(at(0)).unwrap()), ["p/a.jsonl"]);
    }

    #[test]
    fn a_file_modified_one_second_early_is_excluded() {
        let root = TempRoot::new("one-second-early");
        written(&root, &[("p/a.jsonl", -1)]);
        assert!(root.scan(at(0)).unwrap().is_empty());
    }

    #[test]
    fn only_jsonl_files_are_collected() {
        let root = TempRoot::new("only-jsonl");
        written(
            &root,
            &[("p/a.jsonl", 0), ("p/notes.txt", 0), ("p/a.json", 0)],
        );
        assert_eq!(root.relative(&root.scan(at(-3600)).unwrap()), ["p/a.jsonl"]);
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

    #[test]
    fn an_empty_root_scans_to_nothing() {
        let root = TempRoot::new("empty");
        assert!(root.scan(at(0)).unwrap().is_empty());
    }

    #[test]
    fn a_missing_root_is_an_error() {
        let missing =
            std::env::temp_dir().join(format!("magic-island-scan-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&missing);
        assert!(cold_scan_paths(&missing, at(0)).is_err());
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

    struct DenyRead {
        path: PathBuf,
    }

    impl DenyRead {
        fn new(path: &Path) -> DenyRead {
            set_readable(path, false);
            DenyRead {
                path: path.to_path_buf(),
            }
        }
    }

    impl Drop for DenyRead {
        fn drop(&mut self) {
            set_readable(&self.path, true);
        }
    }

    #[cfg(unix)]
    fn set_readable(path: &Path, readable: bool) {
        use std::os::unix::fs::PermissionsExt;
        let mode = if readable { 0o755 } else { 0o000 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod runs");
    }

    #[cfg(windows)]
    fn set_readable(path: &Path, readable: bool) {
        if readable {
            icacls(path, &["/remove:d", "*S-1-1-0"]);
        } else {
            icacls(path, &["/deny", "*S-1-1-0:(OI)(CI)(RX)"]);
        }
    }

    #[cfg(windows)]
    fn icacls(path: &Path, args: &[&str]) {
        let mut command = std::process::Command::new("icacls");
        command.arg(path);
        command.args(args);
        let output = command.output().expect("icacls runs");
        assert!(
            output.status.success(),
            "icacls {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stdout)
        );
    }

    #[test]
    fn an_unreadable_subfolder_is_skipped_and_the_scan_goes_on() {
        let root = TempRoot::new("locked-subfolder");
        written(&root, &[("p/a.jsonl", 0)]);
        root.write("locked/b.jsonl", at(0));
        let _denied = DenyRead::new(&root.path.join("locked"));
        assert_eq!(root.relative(&root.scan(at(0)).unwrap()), ["p/a.jsonl"]);
    }

    fn grouped(names: &[&str]) -> Vec<(String, Vec<String>)> {
        let root = PathBuf::from("R");
        let paths: Vec<PathBuf> = names.iter().map(|name| root.join(name)).collect();
        group_by_session(&root, paths)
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
    fn a_subagent_listed_before_its_main_follows_the_main_in_one_group() {
        assert_eq!(
            grouped(&["p/s1/subagents/x.jsonl", "p/s1.jsonl"]),
            [group("s1", &["p/s1.jsonl", "p/s1/subagents/x.jsonl"])]
        );
    }

    #[test]
    fn interleaved_sessions_form_groups_ordered_by_first_appearance() {
        assert_eq!(
            grouped(&[
                "p/s2.jsonl",
                "p/s1/subagents/a.jsonl",
                "p/s1.jsonl",
                "p/s2/subagents/b.jsonl",
            ]),
            [
                group("s2", &["p/s2.jsonl", "p/s2/subagents/b.jsonl"]),
                group("s1", &["p/s1.jsonl", "p/s1/subagents/a.jsonl"]),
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
