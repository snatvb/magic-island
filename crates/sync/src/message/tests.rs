use std::error::Error;

use serde::Deserialize;
use serde_json::json;

use magic_island_domain::session::Provider;
use magic_island_island::{IslandSnapshot, SessionRow};
use magic_island_settings::{Choice, MachineIcon, Settings, SharedBook, SharedNews, SharedParts};

use magic_island_update::{UpdateProgress, UpdateStep, Version};

use super::{Hello, MAX_LINE_BYTES, Message, MessageError, PROTOCOL_VERSION};
use crate::MachineState;
use crate::fixtures::{full_snapshot, idle_snapshot};

fn hello(name: &str) -> Message {
    Message::Hello(Hello {
        version: PROTOCOL_VERSION,
        name: name.to_string(),
        icon: MachineIcon::default(),
        takes_icon: false,
        takes_name: false,
        ..Hello::default()
    })
}

fn state_of(snapshot: &IslandSnapshot) -> Message {
    Message::State(Box::new(MachineState::of(snapshot)))
}

fn state_with_session(name: &str) -> Message {
    let mut row = SessionRow::new(Provider::Claude, "session");
    row.name = name.to_string();
    state_of(&IslandSnapshot {
        rows: vec![row],
        ..idle_snapshot()
    })
}

fn hello_line_of(bytes: usize) -> String {
    let line = |padding: &str| {
        json!({"hello": {"version": 3, "name": "mac", "padding": padding}}).to_string()
    };
    line(&"x".repeat(bytes - line("").len()))
}

fn assert_unreadable(line: &str) {
    let read = Message::from_line(line);
    assert!(
        matches!(read, Err(MessageError::Unreadable(_))),
        "{line}: {read:?}"
    );
}

#[test]
fn every_message_is_one_line_that_reads_back() {
    for (message, start) in [
        (hello("mac"), r#"{"hello":{"#),
        (Message::View(Box::default()), r#"{"view":{"#),
        (state_of(&full_snapshot()), r#"{"state":{"#),
        (state_with_session("a\nb\r\u{2028}"), r#"{"state":{"#),
    ] {
        let line = message.to_line().unwrap();
        assert!(line.starts_with(start), "{line}");
        assert!(line.ends_with("}\n"), "{line}");
        assert_eq!(line.matches(['\n', '\r']).count(), 1, "{line}");
        assert_eq!(Message::from_line(&line).unwrap(), message);
    }
}

#[test]
fn shared_settings_read_back_with_every_kind_of_value_and_a_removed_one() {
    let text = r#"
        period = "7d"
        show_speed = true
        compare_against = ["a", "b"]
        [prices."a/b"]
        input = 3.0
        output = 0.1
        [prices.gone]
        same_as = "a/b"
        [prices."a/b".long_context]
        above_prompt_tokens = 200000
        input = 6.0
        [model_groups]
        mine = ["a/b"]
        [limit_alerts]
        week = [10, 20]
    "#;
    let parts = SharedParts {
        settings: true,
        prices: true,
    };
    let mut settings = Settings::from_toml(text).unwrap();
    let mut book = SharedBook::default();
    book.observe(&settings, parts, 1);
    settings.prices.remove("gone");
    book.observe(&settings, parts, 2);
    let entries = book.entries(parts);
    assert_eq!(entries.len(), 7, "{entries:?}");
    let news = Message::Shared(Box::new(SharedNews { parts, entries }));

    let line = news.to_line().unwrap();

    assert!(line.starts_with(r#"{"shared":{"#), "{line}");
    assert_eq!(Message::from_line(&line).unwrap(), news);
}

#[test]
fn a_ping_is_an_empty_line() {
    assert_eq!(Message::Ping.to_line().unwrap(), "\n");
    for line in ["", "\n", "\r\n", "  \r\n"] {
        assert_eq!(Message::from_line(line).unwrap(), Message::Ping, "{line:?}");
    }
}

#[test]
fn a_line_is_read_up_to_the_limit_without_its_line_break() {
    let longest = hello_line_of(MAX_LINE_BYTES);
    assert_eq!(longest.len(), 262_144);
    let too_long = hello_line_of(MAX_LINE_BYTES + 1);
    for ending in ["", "\n", "\r\n"] {
        let read = Message::from_line(&format!("{longest}{ending}")).unwrap();
        assert_eq!(read, hello("mac"), "{ending:?}");
        let refused = Message::from_line(&format!("{too_long}{ending}"));
        assert!(matches!(refused, Err(MessageError::TooLong)), "{ending:?}");
    }
}

#[test]
fn the_length_is_checked_before_parsing() {
    let garbage = "x".repeat(MAX_LINE_BYTES + 1);
    let refused = Message::from_line(&garbage);
    assert!(matches!(refused, Err(MessageError::TooLong)));
}

#[test]
fn a_state_over_the_limit_is_not_sent() {
    let line_break = 1;
    let frame = state_with_session("").to_line().unwrap().len() - line_break;
    let longest_name = "x".repeat(MAX_LINE_BYTES - frame);

    let longest = state_with_session(&longest_name).to_line().unwrap();
    assert_eq!(longest.len(), MAX_LINE_BYTES + line_break);

    let refused = state_with_session(&format!("{longest_name}x")).to_line();
    assert!(matches!(refused, Err(MessageError::TooLong)));
}

#[derive(Debug, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BodyBeforeIcons {
    Hello { version: u32, name: String },
}

#[test]
fn the_icon_travels_in_a_hello_that_a_build_without_icons_still_reads() {
    for icon in MachineIcon::ALL.iter().copied() {
        let hello = Hello {
            version: 1,
            name: "mac".to_string(),
            icon,
            takes_icon: true,
            takes_name: true,
            ..Hello::default()
        };
        let line = Message::Hello(hello.clone()).to_line().unwrap();
        let word = format!(r#""icon":"{}""#, icon.word());
        assert!(line.contains(&word), "{line}");
        assert_eq!(Message::from_line(&line).unwrap(), Message::Hello(hello));
        let read_before: BodyBeforeIcons = serde_json::from_str(&line).unwrap();
        let expected = BodyBeforeIcons::Hello {
            version: 1,
            name: "mac".to_string(),
        };
        assert_eq!(read_before, expected);
    }
}

#[test]
fn a_hello_without_a_known_icon_comes_from_a_desktop() {
    for line in [
        r#"{"hello":{"version":3,"name":"mac"}}"#,
        r#"{"hello":{"version":3,"name":"mac","icon":"toaster"}}"#,
        r#"{"hello":{"version":3,"name":"mac","icon":5}}"#,
        r#"{"hello":{"version":3,"name":"mac","icon":null}}"#,
        r#"{"hello":{"version":3,"name":"mac","icon":{"word":"cloud"}}}"#,
    ] {
        let expected = Hello {
            version: PROTOCOL_VERSION,
            name: "mac".to_string(),
            icon: MachineIcon::Desktop,
            takes_icon: false,
            takes_name: false,
            ..Hello::default()
        };
        assert_eq!(
            Message::from_line(line).unwrap(),
            Message::Hello(expected),
            "{line}"
        );
    }
}

#[test]
fn a_wished_icon_that_this_build_does_not_know_is_read_as_none() {
    for icon in MachineIcon::ALL.iter().copied() {
        let wish = Message::IconWanted(Some(icon));
        let line = wish.to_line().unwrap();
        assert_eq!(
            line,
            format!("{{\"icon_wanted\":{{\"icon\":\"{}\"}}}}\n", icon.word())
        );
        assert_eq!(Message::from_line(&line).unwrap(), wish);
    }
    for word in [r#""toaster""#, "5", "null"] {
        let line = format!(r#"{{"icon_wanted":{{"icon":{word}}}}}"#);
        assert_eq!(
            Message::from_line(&line).unwrap(),
            Message::IconWanted(None)
        );
    }
}

#[test]
fn a_wished_name_is_trimmed_and_what_is_not_a_name_is_read_as_none() {
    let longest = "a".repeat(64);
    let cyrillic = "я".repeat(64);
    for name in ["mini-pc", &longest, &cyrillic] {
        let wish = Message::NameWanted(Some(name.to_string()));
        let line = wish.to_line().unwrap();
        assert_eq!(
            line,
            json!({"name_wanted": {"name": name}}).to_string() + "\n"
        );
        assert_eq!(Message::from_line(&line).unwrap(), wish);
    }
    for (value, read_as) in [
        (json!("  mini pc "), Some("mini pc")),
        (json!("a".repeat(65)), None),
        (json!("a/b"), None),
        (json!("a\u{7}"), None),
        (json!(""), None),
        (json!("  "), None),
        (json!(5), None),
        (json!(null), None),
        (json!(["mini"]), None),
        (json!({"word": "mini"}), None),
    ] {
        let line = json!({"name_wanted": {"name": value}}).to_string();
        let expected = Message::NameWanted(read_as.map(str::to_string));
        assert_eq!(Message::from_line(&line).unwrap(), expected, "{line}");
    }
    let without_name = Message::from_line(r#"{"name_wanted":{}}"#).unwrap();
    assert_eq!(without_name, Message::NameWanted(None));
}

#[test]
fn a_hello_of_another_version_is_readable() {
    let line = r#"{"hello":{"version":99,"name":"mac","mood":"good"}}"#;
    let expected = Hello {
        version: 99,
        name: "mac".to_string(),
        icon: MachineIcon::default(),
        takes_icon: false,
        takes_name: false,
        ..Hello::default()
    };
    assert_eq!(Message::from_line(line).unwrap(), Message::Hello(expected));
}

#[test]
fn a_machine_name_is_trimmed_and_checked() {
    let latin = "a".repeat(64);
    let cyrillic = "я".repeat(64);
    let padded = format!(" {latin} ");
    for (name, read_as) in [
        ("", None),
        ("  ", None),
        (latin.as_str(), Some(latin.as_str())),
        (&"a".repeat(65), None),
        (&cyrillic, Some(&cyrillic)),
        (&padded, Some(&latin)),
        ("a/b", None),
        ("a\u{7}", None),
        (" mac ", Some("mac")),
    ] {
        let line = json!({"hello": {"version": 3, "name": name}}).to_string();
        match read_as {
            Some(expected) => {
                assert_eq!(Message::from_line(&line).unwrap(), hello(expected));
            }
            None => assert_unreadable(&line),
        }
    }
}

#[test]
fn anything_but_one_known_kind_is_unreadable() {
    for line in [
        r#"{"dance":{}}"#,
        "{}",
        r#"{"hello":{"version":3,"name":"mac"},"view":{}}"#,
        r#"{"hello":{"version":3,"name":"mac"},"hello":{"version":2,"name":"mac"}}"#,
        "[]",
        "7",
        r#""hello""#,
        r#"{"hello":{"version":2"#,
        r#"{"hello":{"version":3,"name":"mac"}} {}"#,
    ] {
        assert_unreadable(line);
    }
}

#[test]
fn the_error_text_never_quotes_the_line() {
    let session = "Secret session";
    let line = json!({"state": {"collapsed": {"idle": {"usd": session}}}}).to_string();
    let error = Message::from_line(&line).unwrap_err();

    let MessageError::Unreadable(cause) = &error else {
        panic!("{error:?}");
    };
    assert!(cause.to_string().contains(session), "{cause}");
    assert!(!error.to_string().contains(session), "{error}");
    assert!(error.source().is_none());
}

fn version_14() -> Option<Version> {
    Version::parse("0.14.1")
}

#[test]
fn every_later_version_reads_the_frozen_hello_and_the_frozen_wish() {
    let frozen_hello = r#"{"hello":{"version":3,"name":"mac","icon":"cloud","takes_icon":true,"takes_name":true,"app":"0.14.1","takes_update":true,"update":{"step":"installing","version":"0.14.1"}}}"#;
    let hello = Hello {
        app: version_14(),
        takes_update: true,
        update: version_14().map(|version| UpdateProgress {
            version,
            step: UpdateStep::Installing,
        }),
        ..Hello::new(" mac ", MachineIcon::Cloud)
    };
    for (line, message) in [
        (frozen_hello, Message::Hello(hello.clone())),
        (
            r#"{"update_wanted":{"version":"0.14.1"}}"#,
            Message::UpdateWanted(version_14()),
        ),
        (
            r#"{"update_state":{"step":"installing","version":"0.14.1"}}"#,
            Message::UpdateState(hello.update),
        ),
        (r#"{"update_state":null}"#, Message::UpdateState(None)),
    ] {
        assert_eq!(message.to_line().unwrap(), format!("{line}\n"));
        assert_eq!(Message::from_line(line).unwrap(), message, "{line}");
    }
    let of_a_later_version = frozen_hello
        .replace(r#""version":3"#, r#""version":99,"mood":[1]"#)
        .replace("installing\"", "installing\",\"why\":{}");
    let read = Message::from_line(&of_a_later_version).unwrap();
    let version = 99;
    assert_eq!(read, Message::Hello(Hello { version, ..hello }));
}

#[test]
fn what_cannot_be_read_about_updates_is_unknown_and_never_spoils_the_message() {
    let long = json!("1".repeat(50_000));
    for value in [
        json!(null),
        json!(5),
        json!("newest"),
        json!("0.14"),
        json!("0.14.1-rc1"),
        json!({"version": 1}),
        json!(["0.14.1"]),
        long,
    ] {
        let fields = json!({"version": 3, "name": "mac", "app": value,
            "takes_update": value, "update": value});
        let line = json!({ "hello": fields }).to_string();
        assert_eq!(Message::from_line(&line).unwrap(), hello("mac"));
        let line = json!({"update_wanted": {"version": value}}).to_string();
        let read = Message::from_line(&line).unwrap();
        assert_eq!(read, Message::UpdateWanted(None));
        let line = json!({ "update_state": value }).to_string();
        let read = Message::from_line(&line).unwrap();
        assert_eq!(read, Message::UpdateState(None));
    }
    let without_version = Message::from_line(r#"{"update_wanted":{}}"#).unwrap();
    assert_eq!(without_version, Message::UpdateWanted(None));
}
