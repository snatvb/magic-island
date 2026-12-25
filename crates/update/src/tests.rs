use std::cell::RefCell;
use std::time::{Duration, Instant};

use super::*;
use crate::UpdateChannel;

const THREE_HOURS: Duration = Duration::from_secs(3 * 60 * 60);

const STABLE: Option<CheckPlan> = Some(CheckPlan {
    channel: UpdateChannel::Stable,
    every: THREE_HOURS,
});

fn three_hourly(channel: UpdateChannel) -> Option<CheckPlan> {
    Some(CheckPlan {
        channel,
        every: THREE_HOURS,
    })
}

const LATEST_JSON: &str = r#"{
  "url": "https://api.github.com/repos/snatvb/magic-island/releases/101",
  "html_url": "https://github.com/snatvb/magic-island/releases/tag/v0.2.0",
  "id": 101,
  "tag_name": "v0.2.0",
  "name": "Magic Island 0.2.0",
  "draft": false,
  "prerelease": false,
  "published_at": "2026-12-06T10:05:00Z",
  "assets": [
    {
      "url": "https://api.github.com/repos/snatvb/magic-island/releases/assets/11",
      "id": 11,
      "name": "Magic-Island-0.2.0-mac.zip",
      "state": "uploaded",
      "size": 5242880,
      "browser_download_url": "https://github.com/snatvb/magic-island/releases/download/v0.2.0/Magic-Island-0.2.0-mac.zip"
    },
    {
      "url": "https://api.github.com/repos/snatvb/magic-island/releases/assets/12",
      "id": 12,
      "name": "magic-island-0.2.0-win.exe",
      "state": "uploaded",
      "size": 6291456,
      "browser_download_url": "https://github.com/snatvb/magic-island/releases/download/v0.2.0/magic-island-0.2.0-win.exe"
    }
  ]
}"#;

fn version(major: u64, minor: u64, patch: u64) -> Version {
    Version {
        major,
        minor,
        patch,
    }
}

fn release(tag: &str) -> Release {
    Release {
        version: Version::parse(tag).expect("test tag is a version"),
        html_url: "https://github.com/snatvb/magic-island/releases/tag/v0.2.0".to_string(),
        assets: Vec::new(),
    }
}

fn reply(status: u16, body: &str) -> HttpReply {
    HttpReply {
        status,
        body: body.as_bytes().to_vec(),
    }
}

#[test]
fn a_version_tag_or_number_parses_and_anything_else_does_not() {
    let cases = [
        ("v0.2.0", Some(version(0, 2, 0))),
        ("1.10.3", Some(version(1, 10, 3))),
        ("v0.2", None),
        ("v0.2.0.1", None),
        ("v0.2.0-rc1", None),
        ("v0.2.0+build", None),
        ("v1.+2.3", None),
        ("vv1.2.3", None),
        ("nightly", None),
        ("", None),
    ];
    for (text, expected) in cases {
        assert_eq!(Version::parse(text), expected, "{text}");
    }
}

#[test]
fn versions_compare_by_number_not_by_text() {
    assert!(version(0, 10, 0) > version(0, 9, 0));
    assert!(version(0, 2, 0) > version(0, 1, 9));
    assert!(version(1, 0, 0) > version(0, 99, 99));
    assert!(version(0, 1, 0) == version(0, 1, 0));
}

#[test]
fn a_newer_release_is_offered_and_an_equal_or_older_one_is_not() {
    let current = version(0, 1, 0);
    let cases = [
        (Some("v0.2.0"), true),
        (Some("v0.1.1"), true),
        (Some("v0.1.0"), false),
        (Some("v0.0.9"), false),
        (None, false),
    ];
    for (tag, offered) in cases {
        let latest = tag.map(release);
        let status = judge(current, latest);
        assert_eq!(status.offered().is_some(), offered, "{tag:?}");
    }
}

#[test]
fn a_release_document_gives_its_version_page_and_assets() {
    let parsed = parse_release(LATEST_JSON.as_bytes()).expect("the sample reads");
    assert_eq!(parsed.version, version(0, 2, 0));
    assert_eq!(
        parsed.html_url,
        "https://github.com/snatvb/magic-island/releases/tag/v0.2.0"
    );
    let names: Vec<&str> = parsed
        .assets
        .iter()
        .map(|asset| asset.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Magic-Island-0.2.0-mac.zip", "magic-island-0.2.0-win.exe"]
    );
    assert_eq!(
        parsed.assets[1].download_url,
        "https://github.com/snatvb/magic-island/releases/download/v0.2.0/magic-island-0.2.0-win.exe"
    );
}

#[test]
fn a_release_without_a_stable_version_tag_is_a_parse_error() {
    let text = LATEST_JSON.replace("\"v0.2.0\",", "\"v0.2.0-rc1\",");
    assert!(matches!(
        parse_release(text.as_bytes()),
        Err(CheckError::Parse(_))
    ));
    assert!(matches!(
        parse_release(b"<html>not json</html>"),
        Err(CheckError::Parse(_))
    ));
}

struct Ask {
    url: String,
    headers: Vec<(String, String)>,
    timeout: Duration,
}

#[derive(Default)]
struct FakeGitHub {
    asked: RefCell<Vec<Ask>>,
}

impl FakeGitHub {
    fn answer(
        &self,
        reply: Result<HttpReply, String>,
    ) -> impl FnOnce(&str, &[(&str, &str)], Duration) -> Result<HttpReply, String> + '_ {
        move |url, headers, timeout| {
            let headers = headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect();
            self.asked.borrow_mut().push(Ask {
                url: url.to_string(),
                headers,
                timeout,
            });
            reply
        }
    }
}

#[test]
fn the_check_asks_github_for_the_latest_release_with_a_generic_agent() {
    let github = FakeGitHub::default();
    let _ = fetch_latest(github.answer(Ok(reply(200, LATEST_JSON))));
    let asked = github.asked.borrow();
    let first = &asked[0];
    assert_eq!(first.url, LATEST_RELEASE_URL);
    assert!(first.headers.contains(&(
        "User-Agent".to_string(),
        "magic-island-update-check".to_string()
    )));
    assert!(first.headers.contains(&(
        "Accept".to_string(),
        "application/vnd.github+json".to_string()
    )));
    assert_eq!(first.timeout, REQUEST_TIMEOUT);
}

#[test]
fn the_check_reads_each_answer_from_github() {
    let cases: Vec<(Result<HttpReply, String>, Option<Version>)> = vec![
        (Ok(reply(200, LATEST_JSON)), Some(version(0, 2, 0))),
        (Ok(reply(404, "{\"message\":\"Not Found\"}")), None),
    ];
    for (answer, expected) in cases {
        let github = FakeGitHub::default();
        let found = fetch_latest(github.answer(answer)).expect("the answer is readable");
        assert_eq!(found.map(|release| release.version), expected);
    }
}

#[test]
fn one_version_is_asked_by_its_tag_and_another_one_is_no_answer() {
    let cases = [
        (version(0, 2, 0), reply(200, LATEST_JSON), true),
        (version(0, 2, 1), reply(200, LATEST_JSON), false),
        (version(0, 2, 0), reply(404, ""), false),
    ];
    for (wanted, answer, is_found) in cases {
        let github = FakeGitHub::default();
        let found = fetch_version(wanted, github.answer(Ok(answer))).unwrap();
        assert_eq!(found.is_some(), is_found, "{wanted}");
        let expected =
            format!("https://api.github.com/repos/snatvb/magic-island/releases/tags/v{wanted}");
        assert_eq!(github.asked.borrow()[0].url, expected);
    }
}

#[test]
fn a_failed_check_names_its_kind() {
    let cases = [
        (
            Err("no route to host".to_string()),
            CheckError::Transport("no route to host".to_string()),
        ),
        (Ok(reply(503, "")), CheckError::Status(503)),
        (Ok(reply(403, "")), CheckError::Status(403)),
    ];
    for (answer, expected) in cases {
        let github = FakeGitHub::default();
        assert_eq!(fetch_latest(github.answer(answer)), Err(expected));
    }
}

#[test]
fn a_200_answer_that_is_not_a_release_is_a_parse_failure() {
    let github = FakeGitHub::default();
    let result = fetch_latest(github.answer(Ok(reply(200, "{}"))));
    assert!(matches!(result, Err(CheckError::Parse(_))));
}

#[test]
fn only_https_urls_are_fetched() {
    let cases = [
        ("https://api.github.com/x", true),
        ("http://api.github.com/x", false),
        ("ftp://api.github.com/x", false),
        ("api.github.com/x", false),
        ("", false),
    ];
    for (url, allowed) in cases {
        assert_eq!(require_https(url).is_ok(), allowed, "{url}");
    }
}

#[test]
fn the_first_check_starts_at_once_and_the_next_one_three_hours_later() {
    let start = Instant::now();
    let mut schedule = CheckSchedule::default();
    assert!(schedule.check_due(start, STABLE));
    assert!(!schedule.check_due(start + Duration::from_secs(60), STABLE));
    assert!(!schedule.check_due(start + THREE_HOURS - Duration::from_secs(1), STABLE));
    assert!(schedule.check_due(start + THREE_HOURS, STABLE));
    assert!(!schedule.check_due(start + THREE_HOURS + Duration::from_secs(1), STABLE));
}

#[test]
fn a_switched_off_check_sends_nothing_however_long_it_stays_off() {
    let start = Instant::now();
    let mut schedule = CheckSchedule::default();
    assert!(schedule.check_due(start, STABLE));
    for hours in 1..=10 {
        assert!(!schedule.check_due(start + THREE_HOURS * hours, None));
    }
}

#[test]
fn switching_the_check_on_asks_for_exactly_one_check() {
    let start = Instant::now();
    let mut schedule = CheckSchedule::default();
    assert!(schedule.check_due(start, STABLE));
    assert!(!schedule.check_due(start + Duration::from_secs(600), None));
    let on_at = start + Duration::from_secs(1200);
    assert!(schedule.check_due(on_at, STABLE));
    assert!(!schedule.check_due(on_at + Duration::from_secs(1), STABLE));
}

#[test]
fn switching_the_channel_while_the_check_is_on_asks_for_exactly_one_check() {
    let start = Instant::now();
    let mut schedule = CheckSchedule::default();
    assert!(schedule.check_due(start, STABLE));
    let switched_at = start + Duration::from_secs(600);
    assert!(schedule.check_due(switched_at, three_hourly(UpdateChannel::Prerelease)));
    assert!(!schedule.check_due(
        switched_at + Duration::from_secs(1),
        three_hourly(UpdateChannel::Prerelease)
    ));
}

#[test]
fn a_shorter_interval_applies_from_the_last_check() {
    let start = Instant::now();
    let hour = Duration::from_secs(60 * 60);
    let daily = Some(CheckPlan {
        channel: UpdateChannel::Stable,
        every: hour * 24,
    });
    let hourly = Some(CheckPlan {
        channel: UpdateChannel::Stable,
        every: hour,
    });
    let mut schedule = CheckSchedule::default();
    assert!(schedule.check_due(start, daily));
    let switched_at = start + hour * 2;
    assert!(schedule.check_due(switched_at, hourly));
    assert!(!schedule.check_due(switched_at + hour - Duration::from_secs(1), hourly));
    assert!(schedule.check_due(switched_at + hour, hourly));
}

#[test]
fn the_first_failure_of_each_kind_is_logged_and_repeats_are_not() {
    let mut log = FailureLog::default();
    let transport = CheckError::Transport("timeout".to_string());
    let other_transport = CheckError::Transport("dns".to_string());
    assert!(log.is_new_kind(&transport));
    assert!(!log.is_new_kind(&other_transport));
    assert!(log.is_new_kind(&CheckError::Status(503)));
    assert!(!log.is_new_kind(&CheckError::Status(503)));
    assert!(log.is_new_kind(&CheckError::Status(500)));
    assert!(log.is_new_kind(&CheckError::Parse("bad".to_string())));
}

const MIXED_RELEASES_JSON: &str = r#"[
  {"tag_name": "v0.2.0", "html_url": "https://example.test/v0.2.0", "draft": false, "prerelease": false},
  {"tag_name": "v0.3.0", "html_url": "https://example.test/v0.3.0", "draft": false, "prerelease": true},
  {"tag_name": "v0.4.0-beta", "html_url": "https://example.test/v0.4.0-beta", "draft": false, "prerelease": true},
  {"tag_name": "v0.9.0", "html_url": "https://example.test/v0.9.0", "draft": true, "prerelease": true}
]"#;

#[test]
fn each_channel_asks_github_for_its_own_release_list() {
    let cases = [
        (UpdateChannel::Stable, LATEST_RELEASE_URL),
        (UpdateChannel::Prerelease, ALL_RELEASES_URL),
    ];
    for (channel, expected) in cases {
        let github = FakeGitHub::default();
        let _ = fetch_newest(channel, github.answer(Ok(reply(200, LATEST_JSON))));
        assert_eq!(github.asked.borrow()[0].url, expected, "{channel:?}");
    }
}

#[test]
fn the_pre_release_channel_offers_the_newest_usable_release() {
    let github = FakeGitHub::default();
    let found = fetch_newest(
        UpdateChannel::Prerelease,
        github.answer(Ok(reply(200, MIXED_RELEASES_JSON))),
    )
    .expect("the list is readable");
    assert_eq!(found.map(|release| release.version), Some(version(0, 3, 0)));
}

#[test]
fn an_empty_or_missing_release_list_offers_nothing() {
    for answer in [reply(200, "[]"), reply(404, "{}")] {
        let github = FakeGitHub::default();
        let found = fetch_newest(UpdateChannel::Prerelease, github.answer(Ok(answer)));
        assert!(matches!(found, Ok(None)));
    }
}

#[test]
fn a_release_list_that_is_not_a_list_is_a_parse_failure() {
    let github = FakeGitHub::default();
    let result = fetch_newest(
        UpdateChannel::Prerelease,
        github.answer(Ok(reply(200, LATEST_JSON))),
    );
    assert!(matches!(result, Err(CheckError::Parse(_))));
}
