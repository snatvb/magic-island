use super::*;
use std::fs;
use std::time::{Duration, UNIX_EPOCH};

struct TempRoot {
    path: PathBuf,
}

impl TempRoot {
    fn new(name: &str) -> TempRoot {
        let path =
            std::env::temp_dir().join(format!("magic-island-files-{name}-{}", std::process::id()));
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

    fn scan(&self, since: SystemTime) -> io::Result<Vec<ModifiedFile>> {
        modified_since(&self.path, since, "jsonl")
    }

    fn relative(&self, files: &[ModifiedFile]) -> Vec<String> {
        files
            .iter()
            .map(|file| {
                file.path
                    .strip_prefix(&self.path)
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
fn an_empty_root_scans_to_nothing() {
    let root = TempRoot::new("empty");
    assert!(root.scan(at(0)).unwrap().is_empty());
}

#[test]
fn a_missing_root_is_an_error() {
    let missing =
        std::env::temp_dir().join(format!("magic-island-files-missing-{}", std::process::id()));
    let _ = fs::remove_dir_all(&missing);
    assert!(modified_since(&missing, at(0), "jsonl").is_err());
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
