use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;

use magic_island_core::limits::{
    LimitWindow, LimitsCache, LimitsError, is_control_response, parse_claude_usage,
};
use magic_island_win::job::KillOnCloseJob;

use crate::data::DataEvent;

pub const REFRESH_EVERY: Duration = Duration::from_secs(300);
pub const USAGE_REQUEST: &str =
    r#"{"type":"control_request","request_id":"u1","request":{"subtype":"get_usage"}}"#;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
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
            FetchError::NotFound => f.write_str("claude.exe not found"),
            FetchError::Spawn(error) => write!(f, "cannot start claude: {error}"),
            FetchError::NoResponse => f.write_str("claude exited without a usage answer"),
            FetchError::Timeout => f.write_str("claude gave no usage answer in time"),
            FetchError::Invalid(error) => write!(f, "{error}"),
        }
    }
}

pub fn find_claude(
    path_var: Option<OsString>,
    user_profile: Option<OsString>,
    exists: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    for dir in std::env::split_paths(path_var.as_deref().unwrap_or_default()) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let candidate = dir.join("claude.exe");
        if exists(&candidate) {
            return Some(candidate);
        }
    }
    let profile = user_profile.filter(|value| !value.is_empty())?;
    let candidate = PathBuf::from(profile)
        .join(".local")
        .join("bin")
        .join("claude.exe");
    exists(&candidate).then_some(candidate)
}

pub fn fetch_usage(
    command: &UsageCommand,
    timings: FetchTimings,
) -> Result<Vec<LimitWindow>, FetchError> {
    let mut child = Command::new(&command.program)
        .args(&command.args)
        .current_dir(&command.working_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(FetchError::Spawn)?;
    let job = join_kill_job(&child);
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

fn join_kill_job(child: &Child) -> Option<KillOnCloseJob> {
    let job = KillOnCloseJob::new().ok()?;
    job.assign(child.as_raw_handle()).ok()?;
    Some(job)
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
                    Err(error) => eprintln!("limits: {error}"),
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
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const ANSWER: &str = include_str!("../../core/tests/fixtures/claude/get_usage.json");

    static FAKE_PROCESSES: Mutex<()> = Mutex::new(());

    fn one_fake_at_a_time() -> std::sync::MutexGuard<'static, ()> {
        FAKE_PROCESSES
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn quote(text: &str) -> String {
        format!("'{}'", text.replace('\'', "''"))
    }

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path = std::env::temp_dir()
                .join(format!("magic-island-limits-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir { path }
        }

        fn script(&self, body: &str) -> String {
            let pid_log = format!(
                "Set-Content -Path {} -Value $PID\n",
                quote(&self.path.join("pid.txt").display().to_string())
            );
            format!("{pid_log}{body}")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn fake(dir: &TempDir, name: &str, body: &str) -> UsageCommand {
        let script = dir.path.join(format!("{name}.ps1"));
        fs::write(&script, dir.script(body)).unwrap();
        UsageCommand {
            program: PathBuf::from("powershell.exe"),
            args: [
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                script.display().to_string().as_str(),
            ]
            .map(String::from)
            .to_vec(),
            working_dir: dir.path.clone(),
        }
    }

    fn answering(dir: &TempDir, name: &str) -> UsageCommand {
        fake(
            dir,
            name,
            &format!(
                "$null = [Console]::In.ReadLine()\nWrite-Output {}\n",
                quote(ANSWER)
            ),
        )
    }

    fn quick_timings() -> FetchTimings {
        FetchTimings {
            response: Duration::from_secs(5),
            exit_grace: Duration::from_millis(500),
        }
    }

    fn started_pid(dir: &TempDir) -> u32 {
        let text = fs::read_to_string(dir.path.join("pid.txt")).expect("the fake logged its pid");
        text.trim().parse().expect("the pid is a number")
    }

    fn assert_pid_gone(pid: u32) {
        let output = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist runs");
        let listing = String::from_utf8_lossy(&output.stdout);
        assert!(
            !listing.contains(&format!("\"{pid}\"")),
            "process {pid} is alive: {listing}"
        );
    }

    fn fixture_windows() -> Vec<LimitWindow> {
        parse_claude_usage(ANSWER).expect("the fixture parses")
    }

    fn pid_alive(pid: u32) -> bool {
        let output = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
    }

    fn assert_gone(pid: u32) {
        assert!(!pid_alive(pid), "process {pid} is alive");
    }

    struct Leftovers {
        pids: Vec<u32>,
    }

    impl Leftovers {
        fn new() -> Leftovers {
            Leftovers { pids: Vec::new() }
        }

        fn remember(&mut self, pid: u32) {
            self.pids.push(pid);
        }
    }

    impl Drop for Leftovers {
        fn drop(&mut self) {
            for pid in self.pids.iter().copied().filter(|pid| pid_alive(*pid)) {
                let _ = Command::new("taskkill")
                    .args(["/F", "/PID", &pid.to_string()])
                    .output();
            }
        }
    }

    fn grandchild_launcher(pid_file: &Path) -> String {
        let file = pid_file.display().to_string();
        format!(
            "$info = New-Object System.Diagnostics.ProcessStartInfo 'powershell.exe', \
             '-NoProfile -NonInteractive -Command \"Set-Content -Path ''{file}'' -Value $PID; \
             Start-Sleep 60\"'\n\
             $info.UseShellExecute = $false\n\
             $gc = [System.Diagnostics.Process]::Start($info)\n\
             Set-Content -Path {quoted} -Value $gc.Id\n",
            quoted = quote(&file),
        )
    }

    fn wait_for_pid_file(path: &Path) -> u32 {
        let deadline = Instant::now() + Duration::from_secs(8);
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
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_grandchild_holding_stdout_is_killed_on_timeout() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("grand-timeout");
        let grandchild_file = dir.path.join("grandchild.txt");
        let command = fake(
            &dir,
            "grand-timeout",
            &format!(
                "$null = [Console]::In.ReadLine()\n{}\nStart-Sleep -Seconds 60\n",
                grandchild_launcher(&grandchild_file),
            ),
        );
        let mut leftovers = Leftovers::new();

        let timings = FetchTimings {
            response: Duration::from_secs(6),
            exit_grace: Duration::from_secs(1),
        };
        let started = Instant::now();
        let error = fetch_usage(&command, timings).expect_err("no answer arrives");

        assert!(matches!(error, FetchError::Timeout), "{error:?}");
        assert!(
            started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        let child_pid = wait_for_pid_file(&dir.path.join("pid.txt"));
        leftovers.remember(child_pid);
        let grandchild_pid = wait_for_pid_file(&grandchild_file);
        leftovers.remember(grandchild_pid);
        assert_gone(child_pid);
        assert_gone(grandchild_pid);
    }

    #[test]
    fn an_answer_with_a_grandchild_holding_stdout_ends_the_tree() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("grand-answer");
        let grandchild_file = dir.path.join("grandchild.txt");
        let command = fake(
            &dir,
            "grand-answer",
            &format!(
                "$null = [Console]::In.ReadLine()\n{}\nWrite-Output {}\n",
                grandchild_launcher(&grandchild_file),
                quote(ANSWER),
            ),
        );
        let mut leftovers = Leftovers::new();

        let timings = FetchTimings::default();
        let started = Instant::now();
        let windows = fetch_usage(&command, timings).expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        assert!(
            started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        let child_pid = started_pid(&dir);
        leftovers.remember(child_pid);
        let grandchild_pid = wait_for_pid_file(&grandchild_file);
        leftovers.remember(grandchild_pid);
        assert_gone(child_pid);
        assert_gone(grandchild_pid);
    }

    #[test]
    fn an_answer_with_spaces_after_the_type_colon_is_taken() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("spaced");
        let spaced = ANSWER.replace(
            r#""type":"control_response""#,
            r#""type": "control_response""#,
        );
        let command = fake(
            &dir,
            "spaced",
            &format!(
                "Write-Output {}\n$null = [Console]::In.ReadToEnd()\n",
                quote(&spaced),
            ),
        );
        let mut leftovers = Leftovers::new();

        let windows = fetch_usage(&command, FetchTimings::default()).expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        let child_pid = started_pid(&dir);
        leftovers.remember(child_pid);
        assert_gone(child_pid);
    }

    #[test]
    fn a_noise_line_naming_control_response_is_not_the_answer() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("nested-noise");
        let command = fake(
            &dir,
            "nested-noise",
            &format!(
                "Write-Output '{{\"type\":\"assistant\",\"x\":{{\"type\":\"control_response\"}}}}'\n\
                 Write-Output {}\n\
                 $null = [Console]::In.ReadToEnd()\n",
                quote(ANSWER),
            ),
        );
        let mut leftovers = Leftovers::new();

        let windows = fetch_usage(&command, FetchTimings::default()).expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        let child_pid = started_pid(&dir);
        leftovers.remember(child_pid);
        assert_gone(child_pid);
    }

    #[test]
    fn a_child_that_leaves_on_its_own_writes_its_exit_note() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("clean-exit");
        let exited = dir.path.join("exited.txt");
        let command = fake(
            &dir,
            "clean-exit",
            &format!(
                "Write-Output {}\n\
                 $null = [Console]::In.ReadToEnd()\n\
                 Set-Content -Path {} -Value 'left'\n",
                quote(ANSWER),
                quote(&exited.display().to_string()),
            ),
        );
        let mut leftovers = Leftovers::new();

        let windows = fetch_usage(
            &command,
            FetchTimings {
                response: Duration::from_secs(30),
                exit_grace: Duration::from_secs(10),
            },
        )
        .expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        assert!(exited.exists(), "the child left on its own");
        let child_pid = started_pid(&dir);
        leftovers.remember(child_pid);
        assert_gone(child_pid);
    }

    #[test]
    fn the_reader_keeps_draining_after_the_answer_so_the_child_never_blocks() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("drain");
        let exited = dir.path.join("exited.txt");
        let command = fake(
            &dir,
            "drain",
            &format!(
                "$answer = {}\n\
                 $ans = [System.Text.Encoding]::ASCII.GetBytes($answer + [Environment]::NewLine)\n\
                 $bytes = [System.Text.Encoding]::ASCII.GetBytes(('x' * 100) + [Environment]::NewLine)\n\
                 $null = Add-Type -MemberDefinition \
                 '[DllImport(\"kernel32.dll\", SetLastError=true)] public static extern bool \
                 WriteFile(IntPtr h, byte[] data, int n, out int written, IntPtr overlapped); \
                 [DllImport(\"kernel32.dll\")] public static extern IntPtr GetStdHandle(int n);' \
                 -Name Wf -Namespace Pin -PassThru\n\
                 $stdout = [Pin.Wf]::GetStdHandle(-11)\n\
                 $written = 0\n\
                 $null = [Console]::In.ReadLine()\n\
                 foreach ($payload in @($ans, $bytes)) {{\n\
                 $ok = [Pin.Wf]::WriteFile($stdout, $payload, $payload.Length, [ref]$written, [IntPtr]::Zero)\n\
                 if (-not $ok) {{ exit 7 }}\n\
                 }}\n\
                 for ($i = 0; $i -lt 19998; $i++) {{\n\
                 $ok = [Pin.Wf]::WriteFile($stdout, $bytes, $bytes.Length, [ref]$written, [IntPtr]::Zero)\n\
                 if (-not $ok) {{ exit 7 }}\n\
                 }}\n\
                 $null = [Console]::In.ReadToEnd()\n\
                 Set-Content -Path {} -Value 'left'\n",
                quote(ANSWER),
                quote(&exited.display().to_string()),
            ),
        );
        let mut leftovers = Leftovers::new();

        let windows = fetch_usage(
            &command,
            FetchTimings {
                response: Duration::from_secs(30),
                exit_grace: Duration::from_secs(20),
            },
        )
        .expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        assert!(exited.exists(), "the child was never blocked by the reader");
        let child_pid = started_pid(&dir);
        leftovers.remember(child_pid);
        assert_gone(child_pid);
    }

    #[test]
    fn the_child_gets_no_console_window() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("no-console");
        let console = dir.path.join("console.txt");
        let command = fake(
            &dir,
            "no-console",
            &format!(
                "$null = Add-Type -MemberDefinition \
                 '[DllImport(\"kernel32.dll\")] public static extern System.IntPtr \
                 GetConsoleWindow();' -Name W -Namespace K -PassThru\n\
                 Set-Content -Path {} -Value ([K.W]::GetConsoleWindow())\n\
                 Write-Output {}\n\
                 $null = [Console]::In.ReadToEnd()\n",
                quote(&console.display().to_string()),
                quote(ANSWER),
            ),
        );
        let mut leftovers = Leftovers::new();

        let windows = fetch_usage(&command, FetchTimings::default()).expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        let reported = fs::read_to_string(&console).expect("the child reported its console");
        assert_eq!(reported.trim(), "0", "console window handle: {reported}");
        let child_pid = started_pid(&dir);
        leftovers.remember(child_pid);
        assert_gone(child_pid);
    }

    #[test]
    fn the_limits_thread_waits_the_interval_between_attempts() {
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let every = Duration::from_millis(300);
        let handle = spawn_limits_thread(|| None, every, quick_timings(), sink, wake, |_| {})
            .expect("the thread starts");

        events
            .recv_timeout(Duration::from_secs(15))
            .expect("the first event arrives");
        events
            .recv_timeout(Duration::from_secs(15))
            .expect("the second event arrives");
        let after_second = Instant::now();
        events
            .recv_timeout(Duration::from_secs(15))
            .expect("the third event arrives");
        let gap = after_second.elapsed();
        assert!(
            gap >= Duration::from_millis(250) && gap < every + Duration::from_secs(3),
            "{gap:?}"
        );
        drop(events);
        handle.join().expect("the thread ends");
    }

    #[test]
    fn the_refresh_interval_is_five_minutes() {
        assert_eq!(REFRESH_EVERY, Duration::from_secs(300));
    }

    #[test]
    fn the_usage_request_asks_for_get_usage() {
        assert_eq!(
            USAGE_REQUEST,
            r#"{"type":"control_request","request_id":"u1","request":{"subtype":"get_usage"}}"#
        );
    }

    #[test]
    fn the_default_timings_are_thirty_seconds_and_five() {
        let timings = FetchTimings::default();
        assert_eq!(timings.response, Duration::from_secs(30));
        assert_eq!(timings.exit_grace, Duration::from_secs(5));
    }

    #[test]
    fn the_claude_command_carries_the_usage_flags() {
        let command = UsageCommand::claude(
            PathBuf::from("C:\\bin\\claude.exe"),
            PathBuf::from("D:\\tmp"),
        );
        assert_eq!(command.program, PathBuf::from("C:\\bin\\claude.exe"));
        assert_eq!(command.working_dir, PathBuf::from("D:\\tmp"));
        assert_eq!(
            command.args,
            vec![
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
        );
    }

    fn exists_in(paths: &[&str]) -> impl Fn(&Path) -> bool {
        let set: std::collections::HashSet<PathBuf> = paths.iter().map(PathBuf::from).collect();
        move |path| set.contains(path)
    }

    fn os(text: &str) -> OsString {
        OsString::from(text)
    }

    #[test]
    fn find_uses_a_path_directory_holding_claude_exe() {
        assert_eq!(
            find_claude(
                Some(os("C:\\a;C:\\b")),
                None,
                exists_in(&["C:\\b\\claude.exe"]),
            ),
            Some(PathBuf::from("C:\\b\\claude.exe"))
        );
    }

    #[test]
    fn find_takes_the_earliest_path_directory() {
        assert_eq!(
            find_claude(
                Some(os("C:\\a;C:\\b")),
                None,
                exists_in(&["C:\\a\\claude.exe", "C:\\b\\claude.exe"]),
            ),
            Some(PathBuf::from("C:\\a\\claude.exe"))
        );
    }

    #[test]
    fn find_skips_empty_path_entries() {
        assert_eq!(
            find_claude(Some(os(";;C:\\b")), None, exists_in(&["C:\\b\\claude.exe"]),),
            Some(PathBuf::from("C:\\b\\claude.exe"))
        );
    }

    #[test]
    fn find_falls_back_to_the_user_profile() {
        assert_eq!(
            find_claude(
                Some(os("C:\\a")),
                Some(os("C:\\Users\\u")),
                exists_in(&["C:\\Users\\u\\.local\\bin\\claude.exe"]),
            ),
            Some(PathBuf::from("C:\\Users\\u\\.local\\bin\\claude.exe"))
        );
    }

    #[test]
    fn find_prefers_path_over_the_user_profile() {
        assert_eq!(
            find_claude(
                Some(os("C:\\a")),
                Some(os("C:\\Users\\u")),
                exists_in(&["C:\\a\\claude.exe", "C:\\Users\\u\\.local\\bin\\claude.exe",]),
            ),
            Some(PathBuf::from("C:\\a\\claude.exe"))
        );
    }

    #[test]
    fn find_ignores_a_cmd_shim() {
        assert_eq!(
            find_claude(
                Some(os("C:\\a")),
                Some(os("C:\\Users\\u")),
                exists_in(&["C:\\a\\claude.cmd",])
            ),
            None
        );
    }

    #[test]
    fn find_without_environment_gives_nothing() {
        assert_eq!(
            find_claude(None, Some(OsString::new()), exists_in(&[])),
            None
        );
        assert_eq!(find_claude(None, None, exists_in(&[])), None);
        assert_eq!(
            find_claude(Some(OsString::new()), None, exists_in(&[])),
            None
        );
    }

    #[test]
    fn fetch_writes_the_request_reads_the_answer_and_exits_cleanly() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("answer");
        let command = fake(
            &dir,
            "answer",
            &format!(
                "$request = [Console]::In.ReadLine()\n\
                 Set-Content -Path {} -Value $request -NoNewline\n\
                 Set-Content -Path {} -Value (Get-Location).Path -NoNewline\n\
                 Write-Output 'noise before the answer'\n\
                 Write-Output {}\n\
                 $null = [Console]::In.ReadToEnd()\n",
                quote(&dir.path.join("request.txt").display().to_string()),
                quote(&dir.path.join("cwd.txt").display().to_string()),
                quote(ANSWER),
            ),
        );

        let windows = fetch_usage(&command, FetchTimings::default()).expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        let request =
            fs::read_to_string(dir.path.join("request.txt")).expect("the request was saved");
        assert_eq!(request, USAGE_REQUEST);
        let cwd = fs::read_to_string(dir.path.join("cwd.txt")).expect("the cwd was saved");
        assert_eq!(
            fs::canonicalize(cwd.trim()).expect("the reported cwd resolves"),
            fs::canonicalize(&dir.path).expect("the folder resolves")
        );
        assert_pid_gone(started_pid(&dir));
    }

    #[test]
    fn a_silent_cli_times_out_and_is_killed() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("silent");
        let command = fake(
            &dir,
            "silent",
            "$null = [Console]::In.ReadLine()\nStart-Sleep -Seconds 60\n",
        );

        let timings = FetchTimings {
            response: Duration::from_secs(6),
            exit_grace: Duration::from_secs(1),
        };
        let started = Instant::now();
        let error = fetch_usage(&command, timings).expect_err("no answer arrives");

        assert!(matches!(error, FetchError::Timeout), "{error:?}");
        assert!(
            started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert_pid_gone(wait_for_pid_file(&dir.path.join("pid.txt")));
    }

    #[test]
    fn an_answer_is_returned_even_when_the_cli_refuses_to_exit() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("hang");
        let command = fake(
            &dir,
            "hang",
            &format!(
                "$null = [Console]::In.ReadLine()\nWrite-Output {}\nStart-Sleep -Seconds 60\n",
                quote(ANSWER)
            ),
        );

        let timings = FetchTimings {
            response: Duration::from_secs(10),
            exit_grace: Duration::from_secs(1),
        };
        let started = Instant::now();
        let windows = fetch_usage(&command, timings).expect("an answer arrives");

        assert_eq!(windows, fixture_windows());
        assert!(
            started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
        assert_pid_gone(started_pid(&dir));
    }

    #[test]
    fn a_cli_that_quits_without_printing_gives_no_response() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("quit");
        let command = fake(&dir, "quit", "$null = [Console]::In.ReadLine()\n");

        let error = fetch_usage(&command, FetchTimings::default())
            .expect_err("the cli quits without an answer");

        assert!(matches!(error, FetchError::NoResponse), "{error:?}");
        assert_pid_gone(started_pid(&dir));
    }

    #[test]
    fn an_error_control_response_is_invalid() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("error");
        let command = fake(
            &dir,
            "error",
            "$null = [Console]::In.ReadLine()\n\
             Write-Output '{\"type\":\"control_response\",\"response\":{\"subtype\":\"error\"}}'\n",
        );

        let error = fetch_usage(&command, FetchTimings::default())
            .expect_err("the answer is an error response");

        assert!(matches!(error, FetchError::Invalid(_)), "{error:?}");
        assert_pid_gone(started_pid(&dir));
    }

    #[test]
    fn a_missing_program_reports_spawn_failure() {
        let dir = TempDir::new("missing");
        let command = UsageCommand {
            program: dir.path.join("missing.exe"),
            args: Vec::new(),
            working_dir: dir.path.clone(),
        };

        let error =
            fetch_usage(&command, FetchTimings::default()).expect_err("the program does not exist");

        assert!(matches!(error, FetchError::Spawn(_)), "{error:?}");
    }

    #[test]
    fn every_error_text_is_the_promised_one() {
        assert_eq!(FetchError::NotFound.to_string(), "claude.exe not found");
        assert_eq!(
            FetchError::Spawn(io::Error::other("boom")).to_string(),
            "cannot start claude: boom"
        );
        assert_eq!(
            FetchError::NoResponse.to_string(),
            "claude exited without a usage answer"
        );
        assert_eq!(
            FetchError::Timeout.to_string(),
            "claude gave no usage answer in time"
        );
        let parse_error = parse_claude_usage("not json").expect_err("not json fails to parse");
        let parser_text = parse_error.to_string();
        assert_eq!(FetchError::Invalid(parse_error).to_string(), parser_text);
    }

    #[test]
    fn an_unparsable_answer_is_reported_without_the_answer_text() {
        let line = r#"{"type":"control_response","response":{"subtype":"success","response":{"secret":"s3cr3t"}}}"#;
        let error = FetchError::Invalid(
            parse_claude_usage(line).expect_err("the answer has no rate_limits"),
        );

        let text = error.to_string();

        assert!(text.contains("no rate_limits"), "{text}");
        assert!(!text.contains("s3cr3t"), "{text}");
    }

    #[test]
    fn read_fake_limits_parses_the_fixture_file() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../core/tests/fixtures/claude/get_usage.json");

        let windows = read_fake_limits(&path).expect("the fixture reads");

        assert_eq!(windows, fixture_windows());
    }

    #[test]
    fn read_fake_limits_names_a_missing_file() {
        let dir = TempDir::new("fake-missing");
        let path = dir.path.join("absent.json");

        let error = read_fake_limits(&path).expect_err("the file does not exist");

        assert!(error.contains(&path.display().to_string()), "{error}");
    }

    #[test]
    fn read_fake_limits_names_an_unparsable_file() {
        let dir = TempDir::new("fake-bad");
        let path = dir.path.join("usage.json");
        fs::write(&path, "not json").unwrap();

        let error = read_fake_limits(&path).expect_err("not json does not parse");

        assert!(error.contains(&path.display().to_string()), "{error}");
    }

    #[test]
    fn the_limits_thread_reports_the_answer_and_keeps_refreshing() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("thread-answer");
        let command = answering(&dir, "answer");
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let handle = spawn_limits_thread(
            move || Some(command.clone()),
            Duration::from_millis(200),
            quick_timings(),
            sink,
            wake,
            |_| {},
        )
        .expect("the thread starts");

        let first = events
            .recv_timeout(Duration::from_secs(15))
            .expect("the first event arrives");
        assert_eq!(first, DataEvent::Limits(fixture_windows()));
        let second = events
            .recv_timeout(Duration::from_secs(15))
            .expect("a second event arrives");
        assert!(matches!(second, DataEvent::Limits(_)), "{second:?}");
        drop(events);
        handle.join().expect("the thread ends");
    }

    #[test]
    fn a_lost_cli_keeps_the_last_good_answer() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("thread-cache");
        let command = answering(&dir, "answer");
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let handle = spawn_limits_thread(
            move || {
                if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                    Some(command.clone())
                } else {
                    None
                }
            },
            Duration::from_millis(200),
            quick_timings(),
            sink,
            wake,
            |_| {},
        )
        .expect("the thread starts");

        let first = events
            .recv_timeout(Duration::from_secs(15))
            .expect("the first event arrives");
        assert_eq!(first, DataEvent::Limits(fixture_windows()));
        let second = events
            .recv_timeout(Duration::from_secs(15))
            .expect("a second event arrives");
        assert_eq!(second, DataEvent::Limits(fixture_windows()));
        drop(events);
        handle.join().expect("the thread ends");
    }

    #[test]
    fn a_thread_without_a_cli_sends_empty_limits() {
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let handle = spawn_limits_thread(
            || None,
            Duration::from_millis(200),
            quick_timings(),
            sink,
            wake,
            |_| {},
        )
        .expect("the thread starts");

        let first = events
            .recv_timeout(Duration::from_secs(5))
            .expect("an event arrives");
        assert_eq!(first, DataEvent::Limits(Vec::new()));
        drop(events);
        handle.join().expect("the thread ends");
    }

    #[test]
    fn the_thread_reports_each_fetch_before_sending_its_result() {
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();
        let reports = Arc::new(Mutex::new(Vec::new()));
        let seen = reports.clone();

        let handle = spawn_limits_thread(
            || None,
            Duration::from_millis(200),
            quick_timings(),
            sink,
            wake,
            move |busy| {
                if let Ok(mut seen) = seen.lock() {
                    seen.push(busy);
                }
            },
        )
        .expect("the thread starts");

        events
            .recv_timeout(Duration::from_secs(5))
            .expect("an event arrives");
        assert!(
            reports.lock().expect("reports").starts_with(&[true, false]),
            "a fetch is reported as started and finished before its result is sent"
        );
        drop(events);
        handle.join().expect("the thread ends");
    }

    #[test]
    fn the_first_attempt_happens_before_the_first_wait() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("thread-first");
        let command = answering(&dir, "first");
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let handle = spawn_limits_thread(
            move || Some(command.clone()),
            Duration::from_secs(60),
            quick_timings(),
            sink,
            wake,
            |_| {},
        )
        .expect("the thread starts");

        let first = events
            .recv_timeout(Duration::from_secs(15))
            .expect("the first event arrives without waiting for the interval");
        assert!(
            matches!(&first, DataEvent::Limits(windows) if !windows.is_empty()),
            "{first:?}"
        );
        drop(events);
        drop(handle);
    }

    #[test]
    fn the_thread_returns_when_the_receiver_is_gone() {
        let _serial = one_fake_at_a_time();
        let dir = TempDir::new("thread-drop");
        let command = answering(&dir, "answer");
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let timings = quick_timings();
        let handle = spawn_limits_thread(
            move || Some(command.clone()),
            Duration::from_millis(200),
            timings,
            sink,
            wake,
            |_| {},
        )
        .expect("the thread starts");

        events
            .recv_timeout(Duration::from_secs(15))
            .expect("the first event arrives");
        drop(events);

        let started = Instant::now();
        handle.join().expect("the thread ends");
        assert!(
            started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_limits_thread_is_named_limits() {
        let (names, names_rx) = mpsc::channel();
        let (sink, events) = mpsc::channel();
        let (_wake_sender, wake) = mpsc::channel();

        let handle = spawn_limits_thread(
            move || {
                let _ = names.send(thread::current().name().unwrap_or_default().to_string());
                None
            },
            Duration::from_millis(200),
            quick_timings(),
            sink,
            wake,
            |_| {},
        )
        .expect("the thread starts");

        let name = names_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("a name arrives");
        assert_eq!(name, "limits");
        drop(events);
        handle.join().expect("the thread ends");
    }

    #[test]
    fn a_queued_wake_returns_the_wait_immediately() {
        let (sender, wake) = mpsc::channel();
        sender.send(()).expect("the receiver is alive");

        let started = Instant::now();
        wait_for_wake(&wake, Duration::from_secs(2));

        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn five_queued_wakes_return_one_wait() {
        let (sender, wake) = mpsc::channel();
        for _ in 0..5 {
            sender.send(()).expect("the receiver is alive");
        }

        let started = Instant::now();
        wait_for_wake(&wake, Duration::from_secs(2));
        let elapsed = started.elapsed();

        assert!(elapsed < Duration::from_millis(200), "{elapsed:?}");
        assert!(
            matches!(wake.try_recv(), Err(mpsc::TryRecvError::Empty)),
            "the queue still holds wakes"
        );
    }

    #[test]
    fn an_absent_wake_waits_the_full_interval() {
        let (_sender, wake) = mpsc::channel();

        let started = Instant::now();
        wait_for_wake(&wake, Duration::from_millis(300));

        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_wake_from_another_thread_ends_the_wait() {
        let (sender, wake) = mpsc::channel();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            let _ = sender.send(());
        });

        let started = Instant::now();
        wait_for_wake(&wake, Duration::from_secs(5));

        assert!(
            started.elapsed() < Duration::from_secs(1),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_gone_sender_still_waits_the_interval() {
        let (sender, wake) = mpsc::channel();
        drop(sender);

        let started = Instant::now();
        wait_for_wake(&wake, Duration::from_millis(300));

        assert!(
            started.elapsed() >= Duration::from_millis(300),
            "{:?}",
            started.elapsed()
        );
    }
}
