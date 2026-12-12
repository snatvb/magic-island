use super::*;

#[test]
fn subagent_row_routes_answers_to_the_parent_and_yields_only_the_parent() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("c1", Some("p1"), None, None, None, None));
    store.apply_answer(answer(
        "c1",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(100, 20),
        0.5,
    ));
    assert_eq!(store.sessions().count(), 1);
    let parent = session(&store, "p1");
    assert_eq!(parent.message_count(), 1);
    let cost = parent.cost_total(&PriceTable::embedded());
    assert!(within(cost, 0.5), "{cost:?}");
}

#[test]
fn answer_before_its_session_row_is_kept_and_the_row_fills_the_rest() {
    let mut store = store_with_answers([answer(
        "s1",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(100, 20),
        0.5,
    )]);
    store.apply_session(row(
        "s1",
        None,
        Some("J:\\proj\\demo"),
        Some("Fix the build"),
        Some(at(10, 0)),
        None,
    ));
    let session = session(&store, "s1");
    assert_eq!(session.name(), "Fix the build");
    assert_eq!(session.message_count(), 1);
    assert_eq!(session.turn().running_since(at(10, 4)), Some(at(10, 0)));
}

#[test]
fn subagent_answer_before_its_row_moves_into_the_parent() {
    let mut store = store_with_answers([answer(
        "c1",
        "m1",
        "gateway/qwen3.8-flash-next",
        usage(100, 20),
        0.5,
    )]);
    store.apply_session(row(
        "p1",
        None,
        None,
        None,
        Some(at(10, 0)),
        Some(at(10, 5)),
    ));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    assert_eq!(store.sessions().count(), 1);
    let parent = session(&store, "p1");
    assert_eq!(parent.message_count(), 1);
    let cost = parent.cost_total(&PriceTable::embedded());
    assert!(within(cost, 0.5), "{cost:?}");
    assert_eq!(parent.turn().running_since(at(10, 8)), None);
}

#[test]
fn child_first_seen_top_level_keeps_its_run_when_moved_into_parent() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("c1", None, None, None, Some(at(10, 0)), None));
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    assert_eq!(store.sessions().count(), 1);
    let parent = session(&store, "p1");
    assert_eq!(parent.running_since(at(10, 4)), Some(at(10, 0)));
}

#[test]
fn a_child_moved_into_its_parent_keeps_its_title_and_late_activity() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row(
        "c1",
        None,
        None,
        Some("explore"),
        Some(at(10, 0)),
        None,
    ));
    store.apply_answer(OpenCodeAnswer {
        at: at(11, 5),
        completed: Some(at(11, 6)),
        ..answer("c1", "m1", "test-model", usage(10, 5), 0.0)
    });
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    let parent = session(&store, "p1");
    let children = parent.running_sub_sessions(at(11, 9));
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].agent, "c1");
    assert_eq!(children[0].name, "explore");
    assert_eq!(children[0].running_since, at(10, 0));
}

fn usage_sum<'a>(usages: impl Iterator<Item = &'a TokenUsage>) -> u64 {
    usages.map(TokenUsage::processed_tokens).sum()
}

#[test]
fn a_sub_session_keeps_its_own_tokens_apart_from_the_parent() {
    let mut store = OpenCodeStore::default();
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    store.apply_answer(answer("p1", "m0", "test-model", usage(1_000, 0), 0.0));
    store.apply_answer(answer("c1", "m1", "test-model", usage(100, 20), 0.0));
    store.apply_answer(answer("c1", "m1", "test-model", usage(100, 30), 0.0));
    let parent = session(&store, "p1");
    assert_eq!(usage_sum(parent.sub_session_usages("c1")), 130);
    assert_eq!(usage_sum(parent.usages()), 1_130);
}

#[test]
fn a_sub_session_seen_top_level_first_brings_its_tokens_into_the_parent() {
    let mut store = store_with_answers([answer("c1", "m1", "test-model", usage(100, 20), 0.0)]);
    store.apply_session(row("c1", Some("p1"), None, None, Some(at(10, 0)), None));
    let parent = session(&store, "p1");
    assert_eq!(usage_sum(parent.sub_session_usages("c1")), 120);
}
