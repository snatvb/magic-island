use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use super::*;

const URL: &str = "https://example.com/a";
const TIMEOUT: Duration = Duration::from_millis(2500);
const PATIENCE: Duration = Duration::from_secs(20);
const EXIT_CODE: i32 = 1 << 8;

struct FakeCurl {
    folder: PathBuf,
}

impl FakeCurl {
    fn new(test: &str, script: &str) -> FakeCurl {
        let name = format!("magic-island-curl-{test}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("curl"), script).unwrap();
        FakeCurl { folder }
    }

    fn command(&self) -> Command {
        let mut command = Command::new("sh");
        command.arg("curl").current_dir(&self.folder);
        command
    }

    fn written(&self, file: &str) -> String {
        fs::read_to_string(self.folder.join(file)).unwrap()
    }
}

impl Drop for FakeCurl {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn config(headers: &[(&str, &str)], body: Option<&[u8]>) -> Vec<String> {
    let config = curl_config(URL, headers, body, TIMEOUT).unwrap();
    let config = String::from_utf8(config).unwrap();
    config.lines().map(str::to_string).collect()
}

fn output(code: i32, stdout: &[u8], stderr: &str) -> Output {
    Output {
        status: ExitStatus::from_raw(code),
        stdout: stdout.to_vec(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

#[test]
fn a_get_follows_redirects_over_https_only_and_ends_in_time() {
    let expected = [
        "silent",
        "show-error",
        "globoff",
        "proto = \"=https\"",
        "proto-redir = \"=https\"",
        "write-out = \"%{http_code}\"",
        "max-time = 2.500",
        "url = \"https://example.com/a\"",
        "header = \"Accept: text/plain\"",
        "location",
    ];
    assert_eq!(config(&[("Accept", "text/plain")], None), expected);
}

#[test]
fn a_post_sends_its_body_and_follows_no_redirect() {
    let config = config(&[], Some(b"{}"));
    assert_eq!(config.last().unwrap(), "data-raw = \"{}\"");
    assert!(!config.contains(&"location".to_string()));
}

#[test]
fn values_cannot_leave_their_quotes() {
    let cases = [
        (r#"a"b"#, r#"a\"b"#),
        (r"a\b", r"a\\b"),
        ("a\nurl = x", r"a\nurl = x"),
        ("a\r\n", r"a\r\n"),
        ("ключ", "ключ"),
    ];
    for (value, quoted) in cases {
        let config = config(&[("Key", value)], Some(value.as_bytes()));
        let header = format!("header = \"Key: {quoted}\"");
        assert!(config.contains(&header), "{config:?}");
        assert_eq!(*config.last().unwrap(), format!("data-raw = \"{quoted}\""));
    }
}

#[test]
fn an_address_without_https_or_a_zero_byte_is_refused() {
    let plain = curl_config("http://example.com", &[], None, TIMEOUT);
    assert_eq!(
        plain.unwrap_err(),
        "only https is allowed: http://example.com"
    );
    let zero = curl_config(URL, &[], Some(b"a\0b"), TIMEOUT);
    assert_eq!(zero.unwrap_err(), "curl cannot send a zero byte");
}

#[test]
fn the_answer_is_the_exact_body_and_the_status_after_it() {
    let cases: [(&[u8], u16, &[u8]); 4] = [
        (b"line\n\0\xff\r\n200", 200, b"line\n\0\xff\r\n"),
        (b"204", 204, b""),
        (b"no such page404", 404, b"no such page"),
        (b"302", 302, b""),
    ];
    for (stdout, status, body) in cases {
        let reply = reply_from(output(0, stdout, "")).unwrap();
        assert_eq!((reply.status, reply.body.as_slice()), (status, body));
    }
}

#[test]
fn a_failure_of_curl_is_an_error_with_its_words() {
    let redirect = "curl: (1) Protocol \"http\" disabled\n";
    let failed = reply_from(output(EXIT_CODE, b"302", redirect));
    let expected = "exit status: 1: curl: (1) Protocol \"http\" disabled";
    assert_eq!(failed.err().unwrap(), expected);
    let silent = reply_from(output(0, b"", ""));
    assert_eq!(silent.err().unwrap(), "curl reported no HTTP status");
}

#[test]
fn a_curl_gets_the_request_through_its_input_and_not_its_arguments() {
    let script = r#"echo "$@" > arguments; cat > input; printf 'a\000b\n200'"#;
    let fake = FakeCurl::new("request", script);
    let config = curl_config(URL, &[("Authorization", "secret")], Some(b"{}"), TIMEOUT).unwrap();

    let output = run(fake.command(), config.clone(), PATIENCE).unwrap();

    let reply = reply_from(output).unwrap();
    assert_eq!((reply.status, reply.body.as_slice()), (200, &b"a\0b\n"[..]));
    assert_eq!(fake.written("arguments"), "--disable --config -\n");
    assert_eq!(fake.written("input").as_bytes(), config);
}

#[test]
fn a_curl_that_outlives_its_timeout_is_killed() {
    let fake = FakeCurl::new("slow", "echo $$ > pid.part; mv pid.part pid; exec sleep 60");
    let patience = Duration::from_millis(500);
    let ended = run(fake.command(), Vec::new(), patience);
    assert_eq!(ended.unwrap_err(), "curl did not end within 500ms");
    let process = Path::new("/proc").join(fake.written("pid").trim());
    let is_running = || {
        let command = fs::read(process.join("cmdline"));
        command.is_ok_and(|command| command.starts_with(b"sleep"))
    };
    let deadline = std::time::Instant::now() + PATIENCE;
    while is_running() {
        assert!(std::time::Instant::now() < deadline, "curl still runs");
        thread::yield_now();
    }
}

#[test]
fn a_missing_curl_is_named() {
    let missing = run(Command::new("/nowhere/curl"), Vec::new(), PATIENCE);
    let expected = "there is no curl program in PATH, install curl";
    assert_eq!(missing.unwrap_err(), expected);
}
