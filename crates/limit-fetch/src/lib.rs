#[macro_use]
extern crate magic_island_log;

use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStderr, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use magic_island_domain::agent::{LimitsProbe, ProbeCommand};
use magic_island_domain::limits::{LimitWindow, LimitsCache, LimitsError};
use magic_island_domain::session::Provider;
use magic_island_platform::job::{KillOnCloseJob, SpawnedTree, spawn_tree};

use magic_island_protocol::DataEvent;

pub const REFRESH_EVERY: Duration = Duration::from_secs(300);
const STDERR_TAIL: usize = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FetchTimings {
    pub response: Duration,
    pub exit_grace: Duration,
    pub exit_poll: Duration,
}

impl Default for FetchTimings {
    fn default() -> FetchTimings {
        FetchTimings {
            response: Duration::from_secs(30),
            exit_grace: Duration::from_secs(5),
            exit_poll: Duration::from_millis(50),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchTrigger {
    Background,
    Explicit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FetchState {
    Idle,
    Pending(FetchTrigger),
}

impl FetchState {
    pub fn spins_ring(self) -> bool {
        matches!(self, FetchState::Pending(FetchTrigger::Explicit))
    }
}

#[derive(Clone)]
pub struct LimitsSource {
    pub provider: Provider,
    pub probe: Arc<dyn LimitsProbe>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitsSchedule {
    pub every: Duration,
    pub timings: FetchTimings,
}

#[derive(Debug)]
pub enum FetchError {
    NotFound(String),
    Spawn(String, io::Error),
    NoResponse(String),
    Explained(String),
    Timeout(String),
    Invalid(LimitsError),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::NotFound(file) => write!(f, "{file} not found"),
            FetchError::Spawn(name, error) => write!(f, "cannot start {name}: {error}"),
            FetchError::NoResponse(name) => {
                write!(f, "{name} exited without a usage answer")
            }
            FetchError::Explained(message) => write!(f, "{message}"),
            FetchError::Timeout(name) => write!(f, "{name} gave no usage answer in time"),
            FetchError::Invalid(error) => write!(f, "{error}"),
        }
    }
}

impl FetchError {
    pub fn problem(&self) -> Option<String> {
        match self {
            FetchError::NotFound(_) => None,
            _ => Some(self.to_string()),
        }
    }
}

pub fn fetch_source(
    source: &LimitsSource,
    timings: FetchTimings,
) -> Result<Vec<LimitWindow>, FetchError> {
    let Some(command) = source.probe.command() else {
        return Err(FetchError::NotFound(format!(
            "{}{}",
            source.probe.name(),
            std::env::consts::EXE_SUFFIX
        )));
    };
    fetch_usage(&source.probe, &command, timings)
}

pub fn fetch_usage(
    probe: &Arc<dyn LimitsProbe>,
    command: &ProbeCommand,
    timings: FetchTimings,
) -> Result<Vec<LimitWindow>, FetchError> {
    let SpawnedTree { mut child, job } = spawn_tree(
        Command::new(&command.program)
            .args(&command.args)
            .current_dir(&command.working_dir)
            .envs(command.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped()),
    )
    .map_err(|error| FetchError::Spawn(probe.name().to_string(), error))?;
    let mut stdin = child.stdin.take().expect("stdin is piped at spawn");
    let stdout = child.stdout.take().expect("stdout is piped at spawn");
    let stderr = child.stderr.take().expect("stderr is piped at spawn");
    let (sender, receiver) = mpsc::channel();
    let reader_probe = Arc::clone(probe);
    let reader = thread::spawn(move || drain_stdout(stdout, sender, reader_probe.as_ref()));
    let (stderr_sender, stderr_receiver) = mpsc::channel();
    thread::spawn(move || drain_stderr(stderr, stderr_sender));
    for request in probe.requests() {
        let _ = writeln!(stdin, "{request}");
    }
    let _ = stdin.flush();
    let outcome = match receiver.recv_timeout(timings.response) {
        Ok(line) => {
            drop(stdin);
            wait_for_exit(&mut child, timings, job.as_ref());
            probe.parse(&line).map_err(FetchError::Invalid)
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            kill_tree_and_wait(&mut child, job.as_ref());
            Err(FetchError::Timeout(probe.name().to_string()))
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            drop(stdin);
            wait_for_exit(&mut child, timings, job.as_ref());
            let stderr_text = stderr_receiver
                .recv_timeout(timings.exit_grace)
                .unwrap_or_default();
            Err(no_answer(probe.as_ref(), &stderr_text))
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

fn no_answer(probe: &dyn LimitsProbe, stderr_text: &str) -> FetchError {
    match probe.explain(stderr_text) {
        Some(message) => FetchError::Explained(message),
        None => FetchError::NoResponse(probe.name().to_string()),
    }
}

fn drain_stderr(mut stderr: ChildStderr, sender: Sender<String>) {
    let mut tail = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stderr.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => keep_tail(&mut tail, &chunk[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = sender.send(String::from_utf8_lossy(&tail).into_owned());
}

fn keep_tail(tail: &mut Vec<u8>, bytes: &[u8]) {
    tail.extend_from_slice(bytes);
    if tail.len() > STDERR_TAIL {
        let excess = tail.len() - STDERR_TAIL;
        tail.drain(..excess);
    }
}

fn drain_stdout(stdout: ChildStdout, sender: Sender<String>, probe: &dyn LimitsProbe) {
    let mut answered = false;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { return };
        if answered || !probe.is_answer(&line) {
            continue;
        }
        answered = true;
        if sender.send(line).is_err() {
            return;
        }
    }
}

fn wait_for_exit(child: &mut Child, timings: FetchTimings, job: Option<&KillOnCloseJob>) {
    let deadline = Instant::now() + timings.exit_grace;
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(timings.exit_poll);
    }
    kill_tree_and_wait(child, job);
}

pub fn read_fake_limits(path: &Path, probe: &dyn LimitsProbe) -> Result<Vec<LimitWindow>, String> {
    let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
    probe
        .parse(text.trim())
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub fn read_first_fake_limits(
    path: &Path,
    sources: &[LimitsSource],
) -> Result<(Provider, Vec<LimitWindow>), String> {
    let first = sources
        .first()
        .ok_or_else(|| "no agent reports limits".to_string())?;
    let windows = read_fake_limits(path, first.probe.as_ref())?;
    Ok((first.provider, windows))
}

struct Watched {
    source: LimitsSource,
    cache: LimitsCache,
    problem: Option<String>,
    shown: bool,
}

pub struct LimitsThread {
    pub sources: Vec<LimitsSource>,
    pub schedule: LimitsSchedule,
    pub sink: Sender<DataEvent>,
    pub wake: Receiver<()>,
    pub fetching: Box<dyn Fn(FetchState) + Send>,
    pub shown: Box<dyn Fn(Provider) -> bool + Send>,
}

pub fn spawn_limits_thread(thread: LimitsThread) -> io::Result<JoinHandle<()>> {
    let LimitsThread {
        sources,
        schedule,
        sink,
        wake,
        fetching,
        shown,
    } = thread;
    thread::Builder::new()
        .name("limits".to_string())
        .spawn(move || {
            let mut watched: Vec<Watched> = sources
                .into_iter()
                .map(|source| Watched {
                    source,
                    cache: LimitsCache::default(),
                    problem: None,
                    shown: false,
                })
                .collect();
            let mut trigger = FetchTrigger::Background;
            loop {
                let now = Utc::now();
                fetching(FetchState::Pending(trigger));
                for entry in &mut watched {
                    entry.shown = shown(entry.source.provider);
                    if entry.shown {
                        record_fetch(entry, now, schedule.timings);
                    }
                }
                fetching(FetchState::Idle);
                for entry in &watched {
                    if sink.send(limits_event(entry, now)).is_err() {
                        return;
                    }
                }
                trigger = wait_for_wake(&wake, schedule.every);
            }
        })
}

fn limits_event(entry: &Watched, now: DateTime<Utc>) -> DataEvent {
    if !entry.shown {
        return DataEvent::Limits {
            provider: entry.source.provider,
            windows: Vec::new(),
            problem: None,
        };
    }
    DataEvent::Limits {
        provider: entry.source.provider,
        windows: entry.cache.current(now),
        problem: entry.problem.clone(),
    }
}

fn record_fetch(entry: &mut Watched, at: DateTime<Utc>, timings: FetchTimings) {
    match fetch_source(&entry.source, timings) {
        Ok(windows) => {
            entry.cache.record_success(at, windows);
            entry.problem = None;
        }
        Err(error) => {
            log_line!("limits: {error}");
            entry.problem = error.problem();
        }
    }
}

pub fn wait_for_wake(wake: &Receiver<()>, every: Duration) -> FetchTrigger {
    let started = Instant::now();
    match wake.recv_timeout(every) {
        Ok(()) => {
            while wake.try_recv().is_ok() {}
            FetchTrigger::Explicit
        }
        Err(mpsc::RecvTimeoutError::Timeout) => FetchTrigger::Background,
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            thread::sleep(every.saturating_sub(started.elapsed()));
            FetchTrigger::Background
        }
    }
}

#[cfg(test)]
mod tests;
