use super::*;

use magic_island_island::SessionRow;

const TITLED: &str = "1b7a90cc-0d5e-4a86-8c1f-93b2e6f4d701";
const UNTITLED: &str = "5f0c1e2d-7ab1-4c55-9e0a-2f6d1b8a9c3e";
const SUBAGENT: &str = "agent-a1";
const FOLDER: &str = "secret-app";
const TASK: &str = "Audit secret-app";
const TITLE_LINE: &str = r#"{"type":"custom-title","customTitle":"Fix the parser"}"#;

fn running_in_the_folder(message_id: &str) -> String {
    let prompt = prompt("2026-12-04T12:00:00.000Z");
    let prompt = prompt.replacen('{', &format!(r#"{{"cwd":"/work/{FOLDER}","#), 1);
    let answer = opus_line("2026-12-04T12:00:20.000Z", message_id, "tool_use");
    format!("{prompt}\n{answer}")
}

fn logs_with_private_names(name: &str) -> TempRoot {
    let root = TempRoot::new(name);
    root.write(
        &format!("p/{TITLED}.jsonl"),
        &format!("{TITLE_LINE}\n{}", running_in_the_folder("msg_titled")),
        None,
    );
    root.write(
        &format!("p/{UNTITLED}.jsonl"),
        &running_in_the_folder("msg_untitled"),
        None,
    );
    root.write(
        &format!("p/{TITLED}/subagents/{SUBAGENT}.jsonl"),
        &running_in_the_folder("msg_subagent"),
        None,
    );
    root.write(
        &format!("p/{TITLED}/subagents/{SUBAGENT}.meta.json"),
        &format!(r#"{{"description":"{TASK}"}}"#),
        None,
    );
    root
}

fn source_of(root: &TempRoot) -> DataSource<Utc> {
    let (_, clock) = movable_clock(utc(NOON));
    scanned_source(root, ViewSettings::default().switches(), clock)
}

fn names(rows: &[SessionRow]) -> Vec<(String, Vec<String>)> {
    let mut names: Vec<(String, Vec<String>)> = rows
        .iter()
        .map(|row| {
            let children = row.children.iter().map(|child| child.name.clone());
            (row.name.clone(), children.collect())
        })
        .collect();
    names.sort();
    names
}

fn named(name: &str, children: &[&str]) -> (String, Vec<String>) {
    let children = children.iter().map(|child| child.to_string());
    (name.to_string(), children.collect())
}

#[test]
fn a_peer_gets_titles_but_no_folder_names_and_no_subagent_tasks() {
    let own = on_period(Period::Today);
    for period in [Period::Today, Period::Days7] {
        let served = Served::started(logs_with_private_names("peers-names"), &own);

        let heard = served.batch([joins("mac", &on_period(period))]);

        assert_eq!(
            names(&source_of(&served.root).snapshot().rows),
            [named("Fix the parser", &[TASK]), named(FOLDER, &[])]
        );
        let sent = state_of(&heard, "mac");
        assert_eq!(
            names(&sent.rows),
            [
                named("5f0c1e2d", &[]),
                named("Fix the parser", &["subagent"])
            ],
            "{period:?}"
        );
        assert!(!format!("{sent:?}").contains(FOLDER), "{sent:?}");
        served.stop();
    }
}

#[test]
fn a_session_known_only_from_the_ledger_is_shared_by_its_short_id() {
    let root = logs_with_private_names("shared-ledger-name");
    let source = source_of(&root);
    let row = |id: &str| SessionRow {
        name: FOLDER.to_string(),
        ..SessionRow::new(Provider::Claude, id)
    };
    let snapshot = IslandSnapshot {
        rows: vec![row("0c44aa17-5e2b-4f0d-b1a9-7d3f6e8c2b50")],
        ..source.snapshot()
    };

    let shared = source.shared_part(snapshot);

    assert_eq!(names(&shared.rows), [named("0c44aa17", &[])]);
}

#[test]
fn a_child_that_is_a_session_itself_is_shared_like_a_session() {
    let root = logs_with_private_names("shared-member-name");
    let source = source_of(&root);
    let row = |id: &str| SessionRow {
        name: FOLDER.to_string(),
        ..SessionRow::new(Provider::Claude, id)
    };
    let snapshot = IslandSnapshot {
        rows: vec![SessionRow {
            children: vec![row(TITLED), row(UNTITLED)],
            ..row(TITLED)
        }],
        ..source.snapshot()
    };

    let shared = source.shared_part(snapshot);

    assert_eq!(
        names(&shared.rows),
        [named("Fix the parser", &["Fix the parser", "5f0c1e2d"])]
    );
}
