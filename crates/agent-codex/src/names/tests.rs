use super::*;

use crate::store::tests::TempRoot;

const CASES: &[(&str, &[Step])] = &[
    (
        "one line",
        &[
            Step::Write(&[r#"{"id":"a","thread_name":"first"}"#]),
            Step::Read(&[("a", "first")]),
            Step::Name("a", Some("first")),
        ],
    ),
    (
        "same id twice, the second wins",
        &[
            Step::Write(&[
                r#"{"id":"a","thread_name":"old"}"#,
                r#"{"id":"a","thread_name":"new"}"#,
            ]),
            Step::Read(&[("a", "old"), ("a", "new")]),
            Step::Name("a", Some("new")),
        ],
    ),
    (
        "missing file is empty",
        &[Step::Read(&[]), Step::Name("a", None)],
    ),
    (
        "broken lines are skipped",
        &[
            Step::Write(&[
                "not json",
                r#"{"id":"a"}"#,
                r#"{"thread_name":"x"}"#,
                r#"{"id":"","thread_name":"empty"}"#,
                r#"{"id":"b","thread_name":"B"}"#,
            ]),
            Step::Read(&[("b", "B")]),
            Step::Name("a", None),
            Step::Name("b", Some("B")),
        ],
    ),
    (
        "appended line is read once",
        &[
            Step::Write(&[r#"{"id":"a","thread_name":"one"}"#]),
            Step::Read(&[("a", "one")]),
            Step::Append(&[r#"{"id":"a","thread_name":"two"}"#]),
            Step::Read(&[("a", "two")]),
            Step::Read(&[]),
            Step::Name("a", Some("two")),
        ],
    ),
    (
        "shrunk file is read from the start",
        &[
            Step::Write(&[
                r#"{"id":"a","thread_name":"one"}"#,
                r#"{"id":"b","thread_name":"two"}"#,
            ]),
            Step::Read(&[("a", "one"), ("b", "two")]),
            Step::Write(&[r#"{"id":"c","thread_name":"three"}"#]),
            Step::Read(&[("c", "three")]),
            Step::Name("a", None),
            Step::Name("c", Some("three")),
        ],
    ),
];

enum Step {
    Write(&'static [&'static str]),
    Append(&'static [&'static str]),
    Read(&'static [(&'static str, &'static str)]),
    Name(&'static str, Option<&'static str>),
}

fn text(lines: &[&str]) -> String {
    lines.iter().map(|line| format!("{line}\n")).collect()
}

fn run_step(root: &TempRoot, names: &mut ThreadNames, step: &Step, case: &str) {
    let path = index_path(&root.path);
    match step {
        Step::Write(lines) => {
            root.write(INDEX_FILE, &text(lines));
        }
        Step::Append(lines) => root.append(INDEX_FILE, &text(lines)),
        Step::Read(expected) => {
            let pairs = names.read(&path).unwrap();
            let got: Vec<(&str, &str)> = pairs
                .iter()
                .map(|(id, name)| (id.as_str(), name.as_str()))
                .collect();
            assert_eq!(got, *expected, "{case}");
        }
        Step::Name(id, expected) => assert_eq!(names.name(id), *expected, "{case}"),
    }
}

#[test]
fn thread_names_keep_the_latest_name() {
    for (index, (case, steps)) in CASES.iter().enumerate() {
        let root = TempRoot::new(&format!("names-{index}"));
        let mut names = ThreadNames::default();
        for step in steps.iter() {
            run_step(&root, &mut names, step, case);
        }
    }
}

pub(crate) fn index_line(id: &str, name: &str) -> String {
    format!(r#"{{"id":"{id}","thread_name":"{name}","updated_at":"2026-12-01T10:00:00Z"}}"#)
}
