use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;

use crate::platform::job::{KillOnCloseJob, SpawnedTree, spawn_tree};
use magic_island_core::limits::{
    LimitWindow, LimitsCache, LimitsError, is_control_response, parse_claude_usage,
};

use crate::data::DataEvent;

pub const REFRESH_EVERY: Duration = Duration::from_secs(300);
pub const USAGE_REQUEST: &str =
    r#"{"type":"control_request","request_id":"u1","request":{"subtype":"get_usage"}}"#;

const EXIT_POLL: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
}

impl UsageCommand {
    pub fn claude(program: PathBuf, working_dir: PathBuf) -> UsageCommand {
        UsageCommand {
            program,
            args: [
                "--print",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--no-session-persistence",
                "--tools",
                "",
            ]
            .map(String::from)
            .to_vec(),
            working_dir,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchTimings {
    pub response: Duration,
    pub exit_grace: Duration,
}

impl Default for FetchTimings {
    fn default() -> FetchTimings {
        FetchTimings {
            response: Duration::from_secs(30),
            exit_grace: Duration::from_secs(5),
        }
    }
}

#[derive(Debug)]
pub enum FetchError {
    NotFound,
    Spawn(io::Error),
    NoResponse,
    Timeout,
    Invalid(LimitsError),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::NotFound => write!(f, "{} not found", claude_file_name()),
            FetchError::Spawn(error) => write!(f, "cannot start claude: {error}"),
            FetchError::NoResponse => f.write_str("claude exited without a usage answer"),
            FetchError::Timeout => f.write_str("claude gave no usage answer in time"),
            FetchError::Invalid(error) => write!(f, "{error}"),
        }
    }
}

fn claude_file_name() -> String {
    format!("claude{}", std::env::consts::EXE_SUFFIX)
}

pub fn find_claude(
    path_var: Option<OsString>,
    user_profile: Option<OsString>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let file_name = claude_file_name();
    for dir in std::env::split_paths(path_var.as_deref().unwrap_or_default()) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join(&file_name);
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    let profile = user_profile.filter(|value| !value.is_empty())?;
    let candidate = PathBuf::from(profile)
        .join(".local")
        .join("bin")
        .join(&file_name);
    exists(&candidate).then_some(candidate)
}

pub fn fetch_usage(
    command: &UsageCommand,
    timings: FetchTimings,
) -> Result<Vec<LimitWindow>, FetchError> {
    let SpawnedTree { mut child, job } = spawn_tree(
        Command::new(&command.program)
            .args(&command.args)
            .current_dir(&command.working_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null()),
    )
    .map_err(FetchError::Spawn)?;
    let mut stdin = child.stdin.take().expect("stdin is piped at spawn");
    let stdout = child.stdout.take().expect("stdout is piped at spawn");
    let (sender, receiver) = mpsc::channel();
    let reader = thread::spawn(move || drain_stdout(stdout, sender));
    let _ = writeln!(stdin, "{USAGE_REQUEST}");
    let _ = stdin.flush();
    let outcome = match receiver.recv_timeout(timings.response) {
        Ok(line) => {
            drop(stdin);
            wait_for_exit(&mut child, timings.exit_grace, job.as_ref());
            parse_claude_usage(&line).map_err(FetchError::Invalid)
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            kill_tree_and_wait(&mut child, job.as_ref());
            Err(FetchError::Timeout)
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            drop(stdin);
            wait_for_exit(&mut child, timings.exit_grace, job.as_ref());
            Err(FetchError::NoResponse)
        }
    };
    end_the_tree(job.as_ref(), reader);
    outcome
}

fn kill_tree(child: &mut Child, job: Option<&KillOnCloseJob>) {
    match job {
        Some(job) => {
            let _ = job.terminate();
        }
        None => {
            let _ = child.kill();
        }
    }
}

fn kill_tree_and_wait(child: &mut Child, job: Option<&KillOnCloseJob>) {
    kill_tree(child, job);
    let _ = child.wait();
}

fn end_the_tree(job: Option<&KillOnCloseJob>, reader: JoinHandle<()>) {
    match job {
        Some(job) => {
            let _ = job.terminate();
            let _ = reader.join();
        }
        None => {
            drop(reader);
        }
    }
}

fn drain_stdout(stdout: ChildStdout, sender: Sender<String>) {
    let mut answered = false;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { return };
        if answered || !is_control_response(&line) {
            continue;
        }
        answered = true;
        if sender.send(line).is_err() {
            return;
        }
    }
}

fn wait_for_exit(child: &mut Child, grace: Duration, job: Option<&KillOnCloseJob>) {
    let deadline = Instant::now() + grace;
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(EXIT_POLL);
    }
    kill_tree_and_wait(child, job);
}

pub fn read_fake_limits(path: &Path) -> Result<Vec<LimitWindow>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    parse_claude_usage(text.trim()).map_err(|error| format!("{}: {error}", path.display()))
}

pub fn spawn_limits_thread(
    locate: impl Fn() -> Option<UsageCommand> + Send + 'static,
    every: Duration,
    timings: FetchTimings,
    sink: Sender<DataEvent>,
    wake: Receiver<()>,
    fetching: impl Fn(bool) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new()
        .name("limits".to_string())
        .spawn(move || {
            let mut cache = LimitsCache::default();
            loop {
                let now = Utc::now();
                fetching(true);
                let outcome = locate().map_or_else(
                    || Err(FetchError::NotFound),
                    |command| fetch_usage(&command, timings),
                );
                fetching(false);
                match outcome {
                    Ok(windows) => cache.record_success(now, windows),
                    Err(error) => log_line!("limits: {error}"),
                }
                if sink.send(DataEvent::Limits(cache.current(now))).is_err() {
                    return;
                }
                wait_for_wake(&wake, every);
            }
        })
}

pub fn wait_for_wake(wake: &Receiver<()>, every: Duration) {
    let started = Instant::now();
    match wake.recv_timeout(every) {
        Ok(()) => while wake.try_recv().is_ok() {},
        Err(mpsc::RecvTimeoutError::Timeout) => {}
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            thread::sleep(every.saturating_sub(started.elapsed()));
        }
    }
}

#[cfg(test)]
mod tests;
