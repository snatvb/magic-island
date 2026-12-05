use crate::island::fixtures::{
    OPUS, child_of_parent, finished, link, linked, opencode_finished, opencode_running, running,
    running_collapse, titled, utc, within,
};
use crate::island::*;

#[test]
fn a_running_child_folds_into_its_finished_parent_row() {
    let parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
    let other = finished("other", OPUS, utc("2026-12-02T11:30:00Z"), 1);
    let snapshot = linked(
        &[parent, child, other],
        &child_of_parent(),
        "2026-12-02T12:00:00Z",
    );
    assert_eq!(snapshot.rows.len(), 2);
    let row = &snapshot.rows[0];
    assert_eq!(row.name, "thread");
    assert_eq!(row.provider, Provider::Claude);
    assert_eq!(row.model, "opus");
    assert!(within(row.cost_usd, 5.0), "{}", row.cost_usd);
    assert_eq!(row.running_since, Some(utc("2026-12-02T11:56:00Z")));
    assert_eq!(row.last_activity, Some(utc("2026-12-02T11:58:00Z")));
    let (providers, total_usd, count) = running_collapse(&snapshot);
    assert_eq!(providers, vec![Provider::OpenCode]);
    assert!(within(total_usd, 5.0), "{total_usd}");
    assert_eq!(count, 1);
}

#[test]
fn a_running_child_shows_as_a_child_of_its_thread_row() {
    let parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    let child = titled(
        opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3),
        "qwen",
    );
    let other = finished("other", OPUS, utc("2026-12-02T11:30:00Z"), 1);
    let snapshot = linked(
        &[parent, child, other],
        &child_of_parent(),
        "2026-12-02T12:00:00Z",
    );
    assert_eq!(snapshot.rows.len(), 2);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].provider, Provider::OpenCode);
    assert_eq!(children[0].name, "qwen");
    assert_eq!(children[0].model, "opus");
    assert!(
        within(children[0].cost_usd, 3.0),
        "{:?}",
        children[0].cost_usd
    );
    assert_eq!(children[0].running_since, Some(utc("2026-12-02T11:56:00Z")));
    assert_eq!(children[0].last_activity, Some(utc("2026-12-02T11:58:00Z")));
    assert!(children[0].children.is_empty());
    assert!(snapshot.rows[1].children.is_empty());
}

#[test]
fn a_finished_thread_row_carries_no_children() {
    let parent = finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2);
    let child = opencode_finished("ses_child", utc("2026-12-02T11:50:00Z"), 3);
    let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert!(snapshot.rows[0].children.is_empty());
    assert!(within(snapshot.rows[0].cost_usd, 5.0));
}

#[test]
fn running_children_are_ordered_by_their_start() {
    let parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    let late = titled(
        opencode_running("ses_alpha", utc("2026-12-02T11:58:00Z"), 1),
        "late",
    );
    let early = titled(
        opencode_running("ses_omega", utc("2026-12-02T11:57:00Z"), 1),
        "early",
    );
    let links = [
        link(
            (Provider::OpenCode, "ses_alpha"),
            (Provider::Claude, "parent"),
        ),
        link(
            (Provider::OpenCode, "ses_omega"),
            (Provider::Claude, "parent"),
        ),
    ];
    let snapshot = linked(&[parent, late, early], &links, "2026-12-02T12:00:00Z");
    let names: Vec<String> = snapshot.rows[0]
        .children
        .iter()
        .map(|child| child.name.clone())
        .collect();
    assert_eq!(names, vec!["early".to_string(), "late".to_string()]);
}

#[test]
fn children_with_the_same_start_order_by_key() {
    let parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    let b = titled(
        opencode_running("ses_b", utc("2026-12-02T11:58:00Z"), 1),
        "bee",
    );
    let a = titled(
        opencode_running("ses_a", utc("2026-12-02T11:58:00Z"), 1),
        "ay",
    );
    let links = [
        link((Provider::OpenCode, "ses_b"), (Provider::Claude, "parent")),
        link((Provider::OpenCode, "ses_a"), (Provider::Claude, "parent")),
    ];
    let snapshot = linked(&[parent, b, a], &links, "2026-12-02T12:00:00Z");
    let names: Vec<String> = snapshot.rows[0]
        .children
        .iter()
        .map(|child| child.name.clone())
        .collect();
    assert_eq!(names, vec!["ay".to_string(), "bee".to_string()]);
}

#[test]
fn the_root_never_shows_as_its_own_child() {
    let parent = titled(
        running("parent", OPUS, utc("2026-12-02T11:55:00Z"), 2),
        "thread",
    );
    let child = titled(
        opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3),
        "qwen",
    );
    let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    let names: Vec<&str> = snapshot.rows[0]
        .children
        .iter()
        .map(|child| child.name.as_str())
        .collect();
    assert_eq!(names, vec!["qwen"]);
}

#[test]
fn children_add_no_rows_and_each_running_child_counts_as_an_agent() {
    let parent = titled(
        finished("parent", OPUS, utc("2026-12-02T11:40:00Z"), 2),
        "thread",
    );
    let one = titled(
        opencode_running("ses_one", utc("2026-12-02T11:57:00Z"), 1),
        "one",
    );
    let two = titled(
        opencode_running("ses_two", utc("2026-12-02T11:58:00Z"), 1),
        "two",
    );
    let links = [
        link(
            (Provider::OpenCode, "ses_one"),
            (Provider::Claude, "parent"),
        ),
        link(
            (Provider::OpenCode, "ses_two"),
            (Provider::Claude, "parent"),
        ),
    ];
    let snapshot = linked(&[parent, one, two], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].children.len(), 2);
    let (providers, total, count) = running_collapse(&snapshot);
    assert_eq!(providers, vec![Provider::OpenCode]);
    assert!(within(total, 4.0), "{total}");
    assert_eq!(
        count, 2,
        "the idle parent is not working; its two running children are"
    );
}

#[test]
fn a_running_thread_counts_its_parent_and_its_child_and_marks_every_running_provider() {
    let parent = running("parent", OPUS, utc("2026-12-02T11:55:00Z"), 2);
    let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
    let snapshot = linked(&[child, parent], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].name, "parent");
    assert_eq!(
        snapshot.rows[0].running_since,
        Some(utc("2026-12-02T11:53:00Z"))
    );
    let (providers, total_usd, count) = running_collapse(&snapshot);
    assert_eq!(providers, vec![Provider::Claude, Provider::OpenCode]);
    assert!(within(total_usd, 5.0), "{total_usd}");
    assert_eq!(count, 2);
}

#[test]
fn a_finished_child_adds_no_provider_mark() {
    let parent = running("parent", OPUS, utc("2026-12-02T11:58:00Z"), 2);
    let child = opencode_finished("ses_child", utc("2026-12-02T11:50:00Z"), 3);
    let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert!(within(snapshot.rows[0].cost_usd, 5.0));
    let (providers, _, count) = running_collapse(&snapshot);
    assert_eq!(providers, vec![Provider::Claude]);
    assert_eq!(count, 1);
}

#[test]
fn a_child_whose_parent_is_absent_keeps_its_own_row() {
    let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
    let other = finished("other", OPUS, utc("2026-12-02T11:30:00Z"), 1);
    let links = [link(
        (Provider::OpenCode, "ses_child"),
        (Provider::Claude, "gone"),
    )];
    let snapshot = linked(&[child, other], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.rows[0].provider, Provider::OpenCode);
    assert!(within(snapshot.rows[0].cost_usd, 3.0));
}
