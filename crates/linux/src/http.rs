use std::io::{self, ErrorKind, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use magic_island_unix::job::{SpawnedTree, spawn_tree};
use magic_island_update::{HttpReply, require_https};

const ONLY_CONFIG_FROM_INPUT: [&str; 3] = ["--disable", "--config", "-"];
const FIXED_OPTIONS: &str = r#"silent
show-error
globoff
proto = "=https"
proto-redir = "=https"
write-out = "%{http_code}"
"#;
const STATUS_DIGITS: usize = 3;
const TIME_TO_END: Duration = Duration::from_secs(1);

pub fn http_get(
    url: &str,
    headers: &[(&str, &str)],
    timeout: Duration,
) -> Result<HttpReply, String> {
    exchange(url, headers, None, timeout)
}

pub fn http_post(
    url: &str,
    headers: &[(&str, &str)],
    body: &[u8],
    timeout: Duration,
) -> Result<HttpReply, String> {
    exchange(url, headers, Some(body), timeout)
}

fn exchange(
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<HttpReply, String> {
    let config = curl_config(url, headers, body, timeout)?;
    let output = run(Command::new("curl"), config, timeout + TIME_TO_END)?;
    reply_from(output)
}

fn curl_config(
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    require_https(url)?;
    let mut config = FIXED_OPTIONS.as_bytes().to_vec();
    config.extend(format!("max-time = {:.3}\n", timeout.as_secs_f64()).bytes());
    add_option(&mut config, "url", url.as_bytes());
    for (name, value) in headers {
        add_option(&mut config, "header", format!("{name}: {value}").as_bytes());
    }
    match body {
        // curl repeats custom headers, an API key too, on the host it is redirected to.
        Some(body) => add_option(&mut config, "data-raw", body),
        None => config.extend(b"location\n"),
    }
    if config.contains(&0) {
        return Err("curl cannot send a zero byte".to_string());
    }
    Ok(config)
}

fn add_option(config: &mut Vec<u8>, name: &str, value: &[u8]) {
    config.extend(name.bytes());
    config.extend(b" = \"");
    for byte in value {
        match byte {
            b'\n' => config.extend(b"\\n"),
            b'\r' => config.extend(b"\\r"),
            b'"' | b'\\' => config.extend([b'\\', *byte]),
            _ => config.push(*byte),
        }
    }
    config.extend(b"\"\n");
}

fn run(mut curl: Command, config: Vec<u8>, patience: Duration) -> Result<Output, String> {
    curl.args(ONLY_CONFIG_FROM_INPUT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let SpawnedTree { mut child, job } = spawn_tree(&mut curl).map_err(not_started)?;
    let (sender, receiver) = mpsc::sync_channel(1);
    let talk = move || {
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(&config);
        }
        let _ = sender.send(child.wait_with_output());
    };
    thread::Builder::new().spawn(talk).map_err(not_started)?;
    let ended = receiver.recv_timeout(patience);
    drop(job);
    ended
        .map_err(|_| format!("curl did not end within {patience:?}"))?
        .map_err(|error| format!("curl cannot be read: {error}"))
}

fn not_started(error: io::Error) -> String {
    match error.kind() {
        ErrorKind::NotFound => "there is no curl program in PATH, install curl".to_string(),
        _ => format!("curl does not start: {error}"),
    }
}

fn reply_from(output: Output) -> Result<HttpReply, String> {
    if !output.status.success() {
        let complaint = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{}: {}", output.status, complaint.trim()));
    }
    let mut body = output.stdout;
    let digits = body.split_off(body.len().saturating_sub(STATUS_DIGITS));
    let status = str::from_utf8(&digits)
        .ok()
        .and_then(|digits| digits.parse().ok())
        .ok_or("curl reported no HTTP status")?;
    Ok(HttpReply { status, body })
}

#[cfg(test)]
mod tests;
