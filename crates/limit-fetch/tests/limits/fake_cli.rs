use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use magic_island_domain::agent::ProbeCommand;

#[cfg(unix)]
mod posix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
use posix as os;
#[cfg(windows)]
use windows as os;

const POLL: Duration = Duration::from_millis(50);
const START_DEADLINE: Duration = Duration::from_secs(8);

static FAKE_PROCESSES: Mutex<()> = Mutex::new(());

pub enum Step {
    ReadRequest,
    ReadRequestInto(PathBuf),
    RecordCwd(PathBuf),
    RecordEnv(String, PathBuf),
    Print(String),
    PrintErr(String),
    Flood(usize),
    FloodErr(usize),
    ReadUntilClosed,
    WriteFile(PathBuf, String),
    Sleep(u32),
    Grandchild(PathBuf),
    #[cfg(windows)]
    ConsoleWindowInto(PathBuf),
}

pub struct TempDir {
    pub path: PathBuf,
}

impl TempDir {
    pub fn new(name: &str) -> TempDir {
        let path =
            std::env::temp_dir().join(format!("magic-island-limits-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

pub fn one_fake_at_a_time() -> MutexGuard<'static, ()> {
    FAKE_PROCESSES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn fake(dir: &TempDir, name: &str, steps: &[Step]) -> ProbeCommand {
    os::command(dir, name, steps)
}

pub fn started_pid(dir: &TempDir) -> u32 {
    let text = fs::read_to_string(dir.path.join("pid.txt")).expect("the fake logged its pid");
    text.trim().parse().expect("the pid is a number")
}

pub fn wait_for_pid_file(path: &Path) -> u32 {
    let deadline = Instant::now() + START_DEADLINE;
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && let Ok(pid) = text.trim().parse::<u32>()
            && pid > 0
        {
            return pid;
        }
        assert!(
            Instant::now() < deadline,
            "{} never held a pid",
            path.display()
        );
        thread::sleep(POLL);
    }
}

pub fn assert_gone(pid: u32) {
    assert!(!os::alive(pid), "process {pid} is alive");
}

pub struct Leftovers {
    pids: Vec<u32>,
}

impl Leftovers {
    pub fn new() -> Leftovers {
        Leftovers { pids: Vec::new() }
    }

    pub fn remember(&mut self, pid: u32) {
        self.pids.push(pid);
    }
}

impl Drop for Leftovers {
    fn drop(&mut self) {
        for pid in self.pids.iter().copied().filter(|pid| os::alive(*pid)) {
            os::kill(pid);
        }
    }
}
