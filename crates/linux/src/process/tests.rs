use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use super::*;

struct FakeProc {
    path: PathBuf,
}

impl FakeProc {
    fn new(test: &str) -> FakeProc {
        let name = format!("magic-island-proc-{test}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        FakeProc { path }
    }

    fn entry(&self, name: &str) -> PathBuf {
        let entry = self.path.join(name);
        fs::create_dir_all(&entry).unwrap();
        entry
    }

    fn process(&self, name: &str, executable: impl AsRef<OsStr>) {
        symlink(executable.as_ref(), self.entry(name).join("exe")).unwrap();
    }
}

impl Drop for FakeProc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn is_agent(path: &str) -> bool {
    path == "/opt/agent"
}

#[test]
fn the_running_test_binary_is_listed() {
    let own = std::env::current_exe().unwrap();
    let listed = running_process(|path| Path::new(path) == own);
    assert_eq!(listed, Some(true));
}

#[test]
fn only_the_executable_of_a_numeric_entry_counts() {
    let cases = [
        ("7", "/opt/agent", true),
        ("7", "/opt/agent (deleted)", true),
        ("7", "/opt/other", false),
        ("self", "/opt/agent", false),
        ("7a", "/opt/agent", false),
    ];
    for (entry, executable, found) in cases {
        let proc = FakeProc::new("numeric");
        proc.process(entry, executable);
        let running = running_in(&proc.path, is_agent);
        assert_eq!(running, Some(found), "{entry} {executable}");
    }
}

#[test]
fn an_entry_that_cannot_be_read_hides_no_other_one() {
    let proc = FakeProc::new("unreadable");
    proc.entry("1");
    fs::write(proc.entry("2").join("exe"), "not a link").unwrap();
    symlink("/nowhere", proc.path.join("3")).unwrap();
    proc.process("4", OsStr::from_bytes(b"/opt/\xff"));
    assert_eq!(running_in(&proc.path, |_| true), Some(false));

    proc.process("5", "/opt/agent");
    assert_eq!(running_in(&proc.path, is_agent), Some(true));
}

#[test]
fn a_proc_folder_that_cannot_be_listed_is_no_answer() {
    let proc = FakeProc::new("missing");
    assert_eq!(running_in(&proc.path.join("none"), |_| true), None);
}
