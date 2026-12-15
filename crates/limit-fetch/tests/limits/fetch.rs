use super::fake_cli::{
    Leftovers, Step, TempDir, assert_gone, fake, one_fake_at_a_time, started_pid, wait_for_pid_file,
};
use super::*;

const PROBE_VAR: &str = "MAGIC_ISLAND_PROBE_HOME";

// The fake writes its pid file about 15 ms after spawn here; 1 s leaves margin for slower Windows startup.
const FAKE_CLI_START_TIMEOUT: Duration = Duration::from_secs(1);

#[test]
fn a_grandchild_holding_stdout_is_killed_on_timeout() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("grand-timeout");
    let grandchild_file = dir.path.join("grandchild.txt");
    let command = fake(
        &dir,
        "grand-timeout",
        &[
            Step::ReadRequest,
            Step::Grandchild(grandchild_file.clone()),
            Step::Sleep(60),
        ],
    );
    let mut leftovers = Leftovers::new();

    let timings = FetchTimings {
        response: FAKE_CLI_START_TIMEOUT,
        exit_grace: Duration::from_secs(1),
    };
    let started = Instant::now();
    let error = fetch_claude(&command, timings).expect_err("no answer arrives");

    assert!(matches!(error, FetchError::Timeout(_)), "{error:?}");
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
        &[
            Step::Grandchild(grandchild_file.clone()),
            Step::Print(ANSWER.to_string()),
        ],
    );
    let mut leftovers = Leftovers::new();

    let timings = FetchTimings::default();
    let started = Instant::now();
    let windows = fetch_claude(&command, timings).expect("an answer arrives");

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
        &[Step::Print(spaced), Step::ReadUntilClosed],
    );
    let mut leftovers = Leftovers::new();

    let windows = fetch_claude(&command, FetchTimings::default()).expect("an answer arrives");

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
        &[
            Step::Print(r#"{"type":"assistant","x":{"type":"control_response"}}"#.to_string()),
            Step::Print(ANSWER.to_string()),
            Step::ReadUntilClosed,
        ],
    );
    let mut leftovers = Leftovers::new();

    let windows = fetch_claude(&command, FetchTimings::default()).expect("an answer arrives");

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
        &[
            Step::Print(ANSWER.to_string()),
            Step::ReadUntilClosed,
            Step::WriteFile(exited.clone(), "left".to_string()),
        ],
    );
    let mut leftovers = Leftovers::new();

    let windows = fetch_claude(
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
        &[
            Step::ReadRequest,
            Step::Print(ANSWER.to_string()),
            Step::Flood(2_000_000),
            Step::ReadUntilClosed,
            Step::WriteFile(exited.clone(), "left".to_string()),
        ],
    );
    let mut leftovers = Leftovers::new();

    let windows = fetch_claude(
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
fn fetch_writes_the_request_reads_the_answer_and_exits_cleanly() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("answer");
    let request_file = dir.path.join("request.txt");
    let cwd_file = dir.path.join("cwd.txt");
    let env_file = dir.path.join("env.txt");
    let mut command = fake(
        &dir,
        "answer",
        &[
            Step::ReadRequestInto(request_file.clone()),
            Step::RecordCwd(cwd_file.clone()),
            Step::RecordEnv(PROBE_VAR.to_string(), env_file.clone()),
            Step::Print("noise before the answer".to_string()),
            Step::Print(ANSWER.to_string()),
            Step::ReadUntilClosed,
        ],
    );
    command.env = vec![(PROBE_VAR.to_string(), "probe home".into())];

    let windows = fetch_claude(&command, FetchTimings::default()).expect("an answer arrives");

    assert_eq!(windows, fixture_windows());
    let env = fs::read_to_string(&env_file).expect("the variable was saved");
    assert_eq!(env, "probe home");
    let request = fs::read_to_string(&request_file).expect("the request was saved");
    assert_eq!(request, USAGE_REQUEST);
    let cwd = fs::read_to_string(&cwd_file).expect("the cwd was saved");
    assert_eq!(
        fs::canonicalize(cwd.trim()).expect("the reported cwd resolves"),
        fs::canonicalize(&dir.path).expect("the folder resolves")
    );
    assert_gone(started_pid(&dir));
}

#[test]
fn a_silent_cli_times_out_and_is_killed() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("silent");
    let command = fake(&dir, "silent", &[Step::ReadRequest, Step::Sleep(60)]);

    let timings = FetchTimings {
        response: FAKE_CLI_START_TIMEOUT,
        exit_grace: Duration::from_secs(1),
    };
    let started = Instant::now();
    let error = fetch_claude(&command, timings).expect_err("no answer arrives");

    assert!(matches!(error, FetchError::Timeout(_)), "{error:?}");
    assert!(
        started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_gone(wait_for_pid_file(&dir.path.join("pid.txt")));
}

#[test]
fn an_answer_is_returned_even_when_the_cli_refuses_to_exit() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("hang");
    let command = fake(
        &dir,
        "hang",
        &[
            Step::ReadRequest,
            Step::Print(ANSWER.to_string()),
            Step::Sleep(60),
        ],
    );

    let timings = FetchTimings {
        response: Duration::from_secs(10),
        exit_grace: Duration::from_millis(200),
    };
    let started = Instant::now();
    let windows = fetch_claude(&command, timings).expect("an answer arrives");

    assert_eq!(windows, fixture_windows());
    assert!(
        started.elapsed() < timings.response + timings.exit_grace + Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert_gone(started_pid(&dir));
}

#[test]
fn a_cli_that_quits_without_printing_gives_no_response() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("quit");
    let command = fake(&dir, "quit", &[Step::ReadRequest]);

    let error = fetch_claude(&command, FetchTimings::default())
        .expect_err("the cli quits without an answer");

    assert!(matches!(error, FetchError::NoResponse(_)), "{error:?}");
    assert_gone(started_pid(&dir));
}

#[test]
fn an_error_control_response_is_invalid() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("error");
    let command = fake(
        &dir,
        "error",
        &[
            Step::ReadRequest,
            Step::Print(
                r#"{"type":"control_response","response":{"subtype":"error"}}"#.to_string(),
            ),
        ],
    );

    let error = fetch_claude(&command, FetchTimings::default())
        .expect_err("the answer is an error response");

    assert!(matches!(error, FetchError::Invalid(_)), "{error:?}");
    assert_gone(started_pid(&dir));
}

#[test]
fn a_missing_program_reports_spawn_failure() {
    let dir = TempDir::new("missing");
    let command = ProbeCommand {
        program: dir.path.join("missing.exe"),
        working_dir: dir.path.clone(),
        ..Default::default()
    };

    let error =
        fetch_claude(&command, FetchTimings::default()).expect_err("the program does not exist");

    assert!(matches!(error, FetchError::Spawn(..)), "{error:?}");
}

#[cfg(windows)]
#[test]
fn the_child_gets_no_console_window() {
    let _serial = one_fake_at_a_time();
    let dir = TempDir::new("no-console");
    let console = dir.path.join("console.txt");
    let command = fake(
        &dir,
        "no-console",
        &[
            Step::ConsoleWindowInto(console.clone()),
            Step::Print(ANSWER.to_string()),
            Step::ReadUntilClosed,
        ],
    );
    let mut leftovers = Leftovers::new();

    let windows = fetch_claude(&command, FetchTimings::default()).expect("an answer arrives");

    assert_eq!(windows, fixture_windows());
    let reported = fs::read_to_string(&console).expect("the child reported its console");
    assert_eq!(reported.trim(), "0", "console window handle: {reported}");
    let child_pid = started_pid(&dir);
    leftovers.remember(child_pid);
    assert_gone(child_pid);
}
