use super::*;

#[test]
fn a_running_collapse_and_row_render_their_values() {
    let mut snapshot = base(vec![row(
        Some("2026-11-25T06:05:00Z"),
        Some("2026-11-25T06:12:00Z"),
        4.50,
        "opus",
        "My thread",
    )]);
    snapshot.collapsed = Collapsed::Running {
        providers: vec![Provider::Claude],
        total_usd: 4.50,
        count: 1,
    };
    let text = dump(&snapshot);
    assert!(
        text.starts_with("collapsed running claude count=1 total=$4.50\nrow claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=My thread\n"),
        "{text}"
    );
}

#[test]
fn an_idle_row_prints_dashes_for_missing_values() {
    let snapshot = base(vec![row(None, None, 0.0, "", "x")]);
    let text = dump(&snapshot);
    assert!(
        text.contains("row claude idle since=- last=- cost=$0.00 model=- name=x\n"),
        "{text}"
    );
}

#[test]
fn a_child_prints_a_sub_line_under_its_row() {
    let mut child = row(
        Some("2026-11-25T06:09:00Z"),
        Some("2026-11-25T06:12:00Z"),
        2.50,
        "qwen3.8-flash-next",
        "qwen",
    );
    child.provider = Provider::OpenCode;
    let mut parent = row(
        Some("2026-11-25T06:05:00Z"),
        Some("2026-11-25T06:12:00Z"),
        4.50,
        "opus",
        "My thread",
    );
    parent.children = vec![child];
    let text = dump(&base(vec![parent]));
    assert!(
        text.contains(
            "row claude running since=2026-11-25T06:05:00Z last=2026-11-25T06:12:00Z cost=$4.50 model=opus name=My thread\n  sub opencode running since=2026-11-25T06:09:00Z last=2026-11-25T06:12:00Z cost=$2.50 model=qwen3.8-flash-next name=qwen\n"
        ),
        "{text}"
    );
}

#[test]
fn rows_and_subs_carry_their_speed_after_the_name_and_dashes_omit_it() {
    let mut parent = row(
        Some("2026-11-25T06:05:00Z"),
        Some("2026-11-25T06:12:00Z"),
        4.50,
        "opus",
        "My thread",
    );
    parent.tokens_per_second = Some(98.5);
    let mut child = row(
        Some("2026-11-25T06:09:00Z"),
        Some("2026-11-25T06:12:00Z"),
        2.50,
        "qwen3.8-flash-next",
        "qwen",
    );
    child.provider = Provider::OpenCode;
    parent.children = vec![child];
    let text = dump(&base(vec![parent]));
    assert!(text.contains("name=My thread tps=98.5\n"), "{text}");
    assert!(text.contains("name=qwen\n"), "{text}");
}
