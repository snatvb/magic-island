use std::path::Path;

use super::program::{EnvValues, locate_program, t3_platform};
use super::*;

const PERCENT_TOLERANCE: f64 = 0.01;
const REAL_ANSWER: &str = r#"{"conversation_id":"","status":"SUCCESS","response":"Gemini Models\tWeekly Limit Remaining\t100%\t2026-12-28T10:52:49Z\n","duration_seconds":0,"num_turns":0,"usage":{"input_tokens":0,"output_tokens":0,"thinking_tokens":0,"cache_read_tokens":0,"total_tokens":0},"command":{"name":"usage","data":{"description":"Within each group, models share a weekly limit.","groups":[{"name":"Gemini Models","description":"Models within this group: Gemini Helium, Gemini Hydrogen","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":1,"reset_time":"2026-12-28T10:52:49Z"}]}]}}}"#;
const LARGER_PLAN: &str = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","window":"weekly","remaining_fraction":0.4327886402606964,"reset_time":"2026-12-08T06:54:52Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":0,"reset_time":"2026-12-02T20:37:12Z"}]},{"name":"Claude and GPT models","buckets":[{"id":"3p-5h","name":"Five Hour Limit Remaining","window":"5h","remaining_fraction":1,"reset_time":"1970-01-01T00:00:00Z"}]}]}}}"#;
const UNKNOWN_WINDOW: &str = r#"{"status":"SUCCESS","command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-month","window":"monthly","remaining_fraction":0.5,"reset_time":"2026-12-28T10:52:49Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":1,"reset_time":"2026-12-02T20:37:12Z"}]}]}}}"#;
const MISSING_FRACTION: &str = r#"{"status":"SUCCESS","command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"id":"gemini-weekly","window":"weekly","reset_time":"2026-12-28T10:52:49Z"},{"id":"gemini-5h","window":"5h","remaining_fraction":0.25,"reset_time":"2026-12-02T20:37:12Z"}]}]}}}"#;
const BLANK_GROUP_NAME: &str = r#"{"status":"SUCCESS","command":{"data":{"groups":[{"name":"   ","buckets":[{"id":"gemini-5h","window":"5h","remaining_fraction":0.5,"reset_time":"2026-12-02T20:37:12Z"},{"id":"3p-weekly","window":"weekly","remaining_fraction":1,"reset_time":"2026-12-08T06:54:52Z"}]}]}}}"#;

fn utc(instant: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(instant)
        .unwrap()
        .with_timezone(&Utc)
}

fn window(
    kind: LimitKind,
    used_percent: f64,
    window_minutes: u32,
    resets_at: Option<&str>,
) -> LimitWindow {
    LimitWindow {
        kind,
        used_percent,
        window_minutes,
        resets_at: resets_at.map(utc),
    }
}

fn assert_windows(name: &str, actual: &[LimitWindow], expected: &[LimitWindow]) {
    assert_eq!(actual.len(), expected.len(), "{name}: {actual:?}");
    for (got, want) in actual.iter().zip(expected) {
        assert_eq!(got.kind, want.kind, "{name}");
        assert_eq!(got.window_minutes, want.window_minutes, "{name}");
        assert_eq!(got.resets_at, want.resets_at, "{name}");
        assert!(
            (got.used_percent - want.used_percent).abs() < PERCENT_TOLERANCE,
            "{name}: {got:?}"
        );
    }
}

#[test]
fn parses_the_windows_of_each_answer() {
    let rows = [
        (
            "real answer: one weekly Gemini window",
            REAL_ANSWER,
            vec![window(
                LimitKind::SevenDay,
                0.0,
                10080,
                Some("2026-12-28T10:52:49Z"),
            )],
        ),
        (
            "larger plan: Gemini 5h and week, then the Claude and GPT group",
            LARGER_PLAN,
            vec![
                window(
                    LimitKind::FiveHour,
                    100.0,
                    300,
                    Some("2026-12-02T20:37:12Z"),
                ),
                window(
                    LimitKind::SevenDay,
                    56.72,
                    10080,
                    Some("2026-12-08T06:54:52Z"),
                ),
                window(
                    LimitKind::FiveHourModel("Claude and GPT".to_string()),
                    0.0,
                    300,
                    None,
                ),
            ],
        ),
        (
            "unknown window name is skipped",
            UNKNOWN_WINDOW,
            vec![window(
                LimitKind::FiveHour,
                0.0,
                300,
                Some("2026-12-02T20:37:12Z"),
            )],
        ),
        (
            "bucket without remaining_fraction is skipped",
            MISSING_FRACTION,
            vec![window(
                LimitKind::FiveHour,
                75.0,
                300,
                Some("2026-12-02T20:37:12Z"),
            )],
        ),
        (
            "blank group name takes its family from the bucket id",
            BLANK_GROUP_NAME,
            vec![
                window(LimitKind::FiveHour, 50.0, 300, Some("2026-12-02T20:37:12Z")),
                window(
                    LimitKind::SevenDayModel("Claude and GPT".to_string()),
                    0.0,
                    10080,
                    Some("2026-12-08T06:54:52Z"),
                ),
            ],
        ),
    ];
    for (name, line, expected) in rows {
        let windows = parse_antigravity_usage(line).unwrap_or_else(|err| panic!("{name}: {err}"));
        assert_windows(name, &windows, &expected);
    }
}

#[test]
fn refuses_answers_that_hold_no_usable_limit() {
    let rows = [
        (
            "status ERROR",
            r#"{"status":"ERROR","command":{"data":{"groups":[]}}}"#,
            "status ERROR",
        ),
        ("not JSON", "Error: Please sign in", "not valid json"),
        (
            "groups missing",
            r#"{"status":"SUCCESS","command":{"data":{}}}"#,
            "missing field",
        ),
        (
            "empty groups",
            r#"{"status":"SUCCESS","command":{"data":{"groups":[]}}}"#,
            "no usable quota",
        ),
    ];
    for (name, line, reason) in rows {
        let Err(error) = parse_antigravity_usage(line) else {
            panic!("{name}: parsed");
        };
        assert!(error.to_string().contains(reason), "{name}: {error}");
    }
}

#[test]
fn recognises_the_usage_answer_line() {
    let probe = AntigravityLimits::new(PathBuf::new());
    let rows = [
        ("real answer", REAL_ANSWER, true),
        ("object without status", r#"{"foo":1}"#, false),
        ("status is not a string", r#"{"status":1}"#, false),
        ("garbage", "Error: Please sign in", false),
    ];
    for (name, line, answer) in rows {
        assert_eq!(probe.is_answer(line), answer, "{name}");
    }
}

#[test]
fn maps_each_platform_to_its_runtime_folder() {
    let rows = [
        ("macos", "aarch64", Some("darwin-arm64")),
        ("windows", "x86_64", Some("win32-x64")),
        ("linux", "x86_64", Some("linux-x64")),
        ("freebsd", "x86_64", None),
    ];
    for (os, arch, platform) in rows {
        assert_eq!(t3_platform(os, arch), platform, "{os} {arch}");
    }
}

#[test]
fn the_usage_command_logs_aside_and_skips_auto_update() {
    let command = AntigravityLimits::new(PathBuf::from("/bin/agy")).command();
    assert_eq!(
        command,
        Some(ProbeCommand {
            program: PathBuf::from("/bin/agy"),
            args: vec![
                "--log-file".to_string(),
                std::env::temp_dir()
                    .join("magic-island-agy-usage.log")
                    .to_string_lossy()
                    .into_owned(),
                "usage".to_string(),
                "--json".to_string(),
            ],
            working_dir: std::env::temp_dir(),
            env: vec![(
                "AGY_CLI_DISABLE_AUTO_UPDATE".to_string(),
                OsString::from("true")
            )],
        })
    );
}

fn env_of(pairs: Vec<(&'static str, OsString)>) -> impl Fn(&str) -> Option<OsString> {
    move |name: &str| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.clone())
    }
}

fn exists_in(paths: Vec<PathBuf>) -> impl Fn(&Path) -> bool {
    move |path: &Path| paths.iter().any(|known| path == known.as_path())
}

fn reads_from(files: Vec<(PathBuf, &'static str)>) -> impl Fn(&Path) -> Option<String> {
    move |path: &Path| {
        files
            .iter()
            .find(|(known, _)| path == known.as_path())
            .map(|(_, text)| text.to_string())
    }
}

struct ProgramCase {
    name: &'static str,
    env: Vec<(&'static str, OsString)>,
    existing: Vec<PathBuf>,
    files: Vec<(PathBuf, &'static str)>,
    platform: Option<&'static str>,
    expected: Option<PathBuf>,
}

const ACTIVE_JSON: &str = concat!(
    r#"{"releaseId":""#,
    "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
    r#""}"#
);

fn path_var(dirs: &[&str]) -> OsString {
    std::env::join_paths(dirs).unwrap()
}

fn agy_exe() -> String {
    format!("agy{}", std::env::consts::EXE_SUFFIX)
}

fn program_cases() -> Vec<ProgramCase> {
    let agy = agy_exe();
    vec![
        ProgramCase {
            name: "PATH hit",
            env: vec![
                ("PATH", path_var(&["/opt/bin", "/usr/bin"])),
                ("HOME", OsString::from("/home/u")),
            ],
            existing: vec![PathBuf::from(format!("/usr/bin/{agy}"))],
            files: vec![],
            platform: None,
            expected: Some(PathBuf::from(format!("/usr/bin/{agy}"))),
        },
        ProgramCase {
            name: "home local bin hit",
            env: vec![
                ("PATH", path_var(&["/usr/bin"])),
                ("HOME", OsString::from("/home/u")),
            ],
            existing: vec![PathBuf::from(format!("/home/u/.local/bin/{agy}"))],
            files: vec![],
            platform: None,
            expected: Some(PathBuf::from(format!("/home/u/.local/bin/{agy}"))),
        },
        ProgramCase {
            name: "LOCALAPPDATA hit",
            env: vec![
                ("LOCALAPPDATA", OsString::from("/local")),
                ("HOME", OsString::from("/home/u")),
            ],
            existing: vec![PathBuf::from("/local/agy/bin/agy.exe")],
            files: vec![],
            platform: None,
            expected: Some(PathBuf::from("/local/agy/bin/agy.exe")),
        },
        ProgramCase {
            name: "T3 runtime hit",
            env: vec![("HOME", OsString::from("/home/u"))],
            existing: vec![PathBuf::from(
                "/home/u/.t3/tools/antigravity-acp/darwin-arm64/versions/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/antigravity",
            )],
            files: vec![(
                PathBuf::from("/home/u/.t3/tools/antigravity-acp/darwin-arm64/active.json"),
                ACTIVE_JSON,
            )],
            platform: Some("darwin-arm64"),
            expected: Some(PathBuf::from(
                "/home/u/.t3/tools/antigravity-acp/darwin-arm64/versions/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/antigravity",
            )),
        },
        ProgramCase {
            name: "T3 runtime on Windows runs agy.exe",
            env: vec![("HOME", OsString::from("/home/u"))],
            existing: vec![PathBuf::from(
                "/home/u/.t3/tools/antigravity-acp/win32-x64/versions/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/agy.exe",
            )],
            files: vec![(
                PathBuf::from("/home/u/.t3/tools/antigravity-acp/win32-x64/active.json"),
                ACTIVE_JSON,
            )],
            platform: Some("win32-x64"),
            expected: Some(PathBuf::from(
                "/home/u/.t3/tools/antigravity-acp/win32-x64/versions/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/agy.exe",
            )),
        },
        ProgramCase {
            name: "PATH wins over the T3 runtime",
            env: vec![
                ("PATH", path_var(&["/usr/bin"])),
                ("HOME", OsString::from("/home/u")),
            ],
            existing: vec![
                PathBuf::from(format!("/usr/bin/{agy}")),
                PathBuf::from(
                    "/home/u/.t3/tools/antigravity-acp/darwin-arm64/versions/0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/antigravity",
                ),
            ],
            files: vec![(
                PathBuf::from("/home/u/.t3/tools/antigravity-acp/darwin-arm64/active.json"),
                ACTIVE_JSON,
            )],
            platform: Some("darwin-arm64"),
            expected: Some(PathBuf::from(format!("/usr/bin/{agy}"))),
        },
        ProgramCase {
            name: "releaseId ../evil is refused",
            env: vec![("HOME", OsString::from("/home/u"))],
            existing: vec![PathBuf::from(
                "/home/u/.t3/tools/antigravity-acp/darwin-arm64/versions/../evil/antigravity",
            )],
            files: vec![(
                PathBuf::from("/home/u/.t3/tools/antigravity-acp/darwin-arm64/active.json"),
                r#"{"releaseId":"../evil"}"#,
            )],
            platform: Some("darwin-arm64"),
            expected: None,
        },
        ProgramCase {
            name: "nothing installed",
            env: vec![
                ("PATH", path_var(&["/usr/bin"])),
                ("HOME", OsString::from("/home/u")),
            ],
            existing: vec![],
            files: vec![],
            platform: Some("darwin-arm64"),
            expected: None,
        },
    ]
}

#[test]
fn locates_the_program_from_each_source() {
    for case in program_cases() {
        let values = EnvValues::read("HOME", env_of(case.env));
        let found = locate_program(
            &values,
            case.platform,
            exists_in(case.existing),
            reads_from(case.files),
        );
        assert_eq!(found, case.expected, "{}", case.name);
    }
}

#[test]
fn an_explicit_flag_or_fixture_mode_decides_before_the_search() {
    let rows = [
        (
            "flag wins over fixture mode",
            Some("/custom/agy"),
            Some("/logs"),
            Some("/custom/agy"),
        ),
        ("fixture mode never searches", None, Some("/logs"), None),
    ];
    for (name, flag, logs_dir, expected) in rows {
        let found =
            antigravity_program(flag.map(Path::new), logs_dir.map(Path::new), "HOME", |_| {
                None
            });
        assert_eq!(found, expected.map(PathBuf::from), "{name}");
    }
}

#[test]
fn explains_a_sign_in_or_an_old_cli_from_stderr() {
    let rows = [
        (
            "sign in",
            "Error: Please sign in to view account usage. Launch the CLI without arguments to sign in.",
            Some("Not signed in. Run the Antigravity CLI (agy) once to sign in."),
        ),
        (
            "old cli",
            "error: unexpected argument \"usage\" found",
            Some("Update the Antigravity CLI to 1.5.22 or newer."),
        ),
        ("unknown", "boom", None),
    ];
    let probe = AntigravityLimits::new(PathBuf::from("agy"));
    for (name, stderr, expected) in rows {
        assert_eq!(
            probe.explain(stderr),
            expected.map(str::to_string),
            "{name}"
        );
    }
}
