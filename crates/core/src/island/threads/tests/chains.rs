use crate::island::fixtures::{
    OPUS, child_of_parent, finished, link, linked, linked_in, opencode_finished, opencode_running,
    running, running_collapse, utc, within,
};
use crate::island::*;
use crate::period::Period;
use chrono::TimeDelta;

#[test]
fn a_chain_folds_into_the_topmost_present_parent() {
    let top = finished("top", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let middle = finished("middle", OPUS, utc("2026-12-02T11:10:00Z"), 2);
    let leaf = opencode_finished("ses_leaf", utc("2026-12-02T11:20:00Z"), 4);
    let links = [
        link(
            (Provider::OpenCode, "ses_leaf"),
            (Provider::Claude, "middle"),
        ),
        link((Provider::Claude, "middle"), (Provider::Claude, "top")),
        link((Provider::Claude, "top"), (Provider::Claude, "not loaded")),
    ];
    let snapshot = linked(&[leaf, middle, top], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].name, "top");
    assert!(within(snapshot.rows[0].cost_usd, 7.0));
    assert_eq!(
        snapshot.rows[0].last_activity,
        Some(utc("2026-12-02T11:20:00Z"))
    );
}

#[test]
fn a_two_session_cycle_folds_into_one_row() {
    let a = finished("aa", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let b = finished("bb", OPUS, utc("2026-12-02T11:10:00Z"), 2);
    let links = [
        link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
        link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
    ];
    let snapshot = linked(&[b, a], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].name, "aa");
    assert!(within(snapshot.rows[0].cost_usd, 3.0));
}

#[test]
fn a_self_link_and_a_link_into_a_cycle_terminate() {
    let a = finished("aa", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let b = finished("bb", OPUS, utc("2026-12-02T11:10:00Z"), 2);
    let c = finished("cc", OPUS, utc("2026-12-02T11:20:00Z"), 4);
    let d = finished("dd", OPUS, utc("2026-12-02T11:30:00Z"), 8);
    let links = [
        link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
        link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
        link((Provider::Claude, "cc"), (Provider::Claude, "bb")),
        link((Provider::Claude, "dd"), (Provider::Claude, "dd")),
    ];
    let snapshot = linked(&[d, c, b, a], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(snapshot.rows[0].name, "dd");
    assert!(within(snapshot.rows[0].cost_usd, 8.0));
    assert_eq!(snapshot.rows[1].name, "aa");
    assert!(within(snapshot.rows[1].cost_usd, 7.0));
}

#[test]
fn folding_leaves_the_day_and_week_totals_alone() {
    let sessions = || {
        vec![
            finished("parent", OPUS, utc("2026-12-02T11:00:00Z"), 2),
            opencode_finished("ses_child", utc("2026-12-01T11:00:00Z"), 3),
        ]
    };
    let folded = linked(&sessions(), &child_of_parent(), "2026-12-02T12:00:00Z");
    let plain = linked(&sessions(), &[], "2026-12-02T12:00:00Z");
    assert_eq!(folded.rows.len(), 1);
    assert!(within(folded.rows[0].cost_usd, 2.0));
    assert!(within(folded.today_usd, 2.0));
    assert!(within(folded.week_usd, 5.0));
    assert!(within(folded.today_usd, plain.today_usd));
    assert!(within(folded.week_usd, plain.week_usd));
    assert_eq!(folded.models_seen, plain.models_seen);
    assert_eq!(folded.collapsed, Collapsed::Idle { usd: Some(2.0) });
}

#[test]
fn a_parent_from_yesterday_shows_today_through_its_child() {
    let parent = finished("parent", OPUS, utc("2026-12-01T11:00:00Z"), 2);
    let child = opencode_finished("ses_child", utc("2026-12-02T11:00:00Z"), 3);
    let snapshot = linked(&[parent, child], &child_of_parent(), "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].name, "parent");
    assert!(within(snapshot.rows[0].cost_usd, 3.0));
}

#[test]
fn folded_children_free_room_under_the_row_limit() {
    let mut sessions: Vec<Session> = (0..8)
        .map(|n| {
            finished(
                &format!("s{n}"),
                OPUS,
                utc(&format!("2026-11-30T10:0{n}:00Z")),
                1,
            )
        })
        .collect();
    sessions.push(opencode_finished("ses_x", utc("2026-11-30T10:09:00Z"), 1));
    let links = [link(
        (Provider::OpenCode, "ses_x"),
        (Provider::Claude, "s0"),
    )];
    let snapshot = linked(&sessions, &links, "2026-11-30T12:00:00Z");
    assert_eq!(snapshot.rows.len(), MAX_ROWS);
    assert_eq!(snapshot.rows[0].name, "s0");
}

#[test]
fn a_chain_with_an_absent_middle_folds_into_the_present_top() {
    let top = finished("top", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let leaf = opencode_finished("ses_leaf", utc("2026-12-02T11:20:00Z"), 4);
    let links = [
        link(
            (Provider::OpenCode, "ses_leaf"),
            (Provider::Claude, "middle"),
        ),
        link((Provider::Claude, "middle"), (Provider::Claude, "top")),
    ];
    let snapshot = linked(&[leaf, top], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "top");
    assert!(within(snapshot.rows[0].cost_usd, 5.0));
}

#[test]
fn a_child_under_two_parents_folds_into_the_last_linked_one() {
    let sessions = || {
        vec![
            finished("pa", OPUS, utc("2026-12-02T11:00:00Z"), 1),
            finished("pb", OPUS, utc("2026-12-02T11:05:00Z"), 2),
            opencode_finished("ses_c", utc("2026-12-02T11:10:00Z"), 4),
        ]
    };
    let to_a = link((Provider::OpenCode, "ses_c"), (Provider::Claude, "pa"));
    let to_b = link((Provider::OpenCode, "ses_c"), (Provider::Claude, "pb"));
    let into_b = linked(
        &sessions(),
        &[to_a.clone(), to_b.clone()],
        "2026-12-02T12:00:00Z",
    );
    let into_a = linked(&sessions(), &[to_b, to_a], "2026-12-02T12:00:00Z");
    let cost_of = |snapshot: &IslandSnapshot, name: &str| {
        snapshot
            .rows
            .iter()
            .find(|row| row.name == name)
            .map(|row| row.cost_usd)
    };
    assert_eq!(cost_of(&into_b, "pb"), Some(6.0));
    assert_eq!(cost_of(&into_b, "pa"), Some(1.0));
    assert_eq!(cost_of(&into_a, "pa"), Some(5.0));
    assert_eq!(cost_of(&into_a, "pb"), Some(2.0));
}

#[test]
fn a_parent_from_the_seven_days_lends_its_row_to_the_child() {
    let parent = finished("parent", OPUS, utc("2026-11-29T20:00:00Z"), 50);
    let child = opencode_running("ses_child", utc("2026-12-02T11:58:00Z"), 3);
    let snapshot = linked_in(
        &[parent, child],
        &child_of_parent(),
        "2026-12-02T12:00:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "parent");
    assert_eq!(snapshot.rows[0].provider, Provider::Claude);
    assert!(within(snapshot.rows[0].cost_usd, 53.0));
    assert!(within(snapshot.week_usd, 53.0));
}

#[test]
fn a_cycle_entered_from_a_lower_key_is_rooted_at_the_cycle_minimum() {
    let entry = finished("a0", OPUS, utc("2026-12-02T11:00:00Z"), 1);
    let b = finished("bb", OPUS, utc("2026-12-02T11:10:00Z"), 2);
    let c = finished("cc", OPUS, utc("2026-12-02T11:20:00Z"), 4);
    let links = [
        link((Provider::Claude, "a0"), (Provider::Claude, "bb")),
        link((Provider::Claude, "bb"), (Provider::Claude, "cc")),
        link((Provider::Claude, "cc"), (Provider::Claude, "bb")),
    ];
    let snapshot = linked(&[entry, b, c], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "bb");
    assert!(within(snapshot.rows[0].cost_usd, 7.0));
}

#[test]
fn a_folded_row_takes_provider_and_model_from_its_root_in_the_middle() {
    let first = finished("first", "claude-sonnet-x", utc("2026-12-02T11:00:00Z"), 1);
    let root = opencode_finished("ses_root", utc("2026-12-02T11:05:00Z"), 2);
    let last = finished("last", "claude-haiku-x", utc("2026-12-02T11:10:00Z"), 1);
    let links = [
        link(
            (Provider::Claude, "first"),
            (Provider::OpenCode, "ses_root"),
        ),
        link((Provider::Claude, "last"), (Provider::OpenCode, "ses_root")),
    ];
    let snapshot = linked(&[first, root, last], &links, "2026-12-02T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "ses_root");
    assert_eq!(snapshot.rows[0].provider, Provider::OpenCode);
    assert_eq!(snapshot.rows[0].model, "opus");
}

#[test]
fn a_chain_whose_top_is_at_the_seven_day_start_roots_at_it() {
    let leaf = opencode_finished("ses_leaf", utc("2026-12-02T11:20:00Z"), 4);
    let middle = finished("middle", OPUS, utc("2026-12-01T11:00:00Z"), 2);
    let top = finished("top", OPUS, utc("2026-11-26T00:00:00Z"), 50);
    let links = [
        link(
            (Provider::OpenCode, "ses_leaf"),
            (Provider::Claude, "middle"),
        ),
        link((Provider::Claude, "middle"), (Provider::Claude, "top")),
    ];
    let snapshot = linked_in(
        &[leaf, middle, top],
        &links,
        "2026-12-02T12:00:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "top");
    assert!(within(snapshot.rows[0].cost_usd, 56.0));
    assert!(within(snapshot.week_usd, 56.0));
}

#[test]
fn a_cycle_with_both_members_in_the_seven_days_roots_at_the_lowest_key() {
    let old = finished("aa", OPUS, utc("2026-11-26T00:00:00Z"), 50);
    let fresh = finished("bb", OPUS, utc("2026-12-02T11:00:00Z"), 2);
    let entry = opencode_finished("ses_e", utc("2026-12-02T11:30:00Z"), 4);
    let links = [
        link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
        link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
        link((Provider::OpenCode, "ses_e"), (Provider::Claude, "aa")),
    ];
    let snapshot = linked_in(
        &[old, fresh, entry],
        &links,
        "2026-12-02T12:00:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "aa");
    assert!(within(snapshot.rows[0].cost_usd, 56.0));
}

#[test]
fn a_cycle_of_seven_day_members_takes_its_entry() {
    let a = finished("aa", OPUS, utc("2026-11-27T11:00:00Z"), 50);
    let b = finished("bb", OPUS, utc("2026-11-27T12:00:00Z"), 60);
    let entry = opencode_finished("ses_e", utc("2026-12-02T11:30:00Z"), 4);
    let links = [
        link((Provider::Claude, "aa"), (Provider::Claude, "bb")),
        link((Provider::Claude, "bb"), (Provider::Claude, "aa")),
        link((Provider::OpenCode, "ses_e"), (Provider::Claude, "aa")),
    ];
    let snapshot = linked_in(
        &[a, b, entry],
        &links,
        "2026-12-02T12:00:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "aa");
    assert_eq!(snapshot.rows[0].provider, Provider::Claude);
    assert!(within(snapshot.rows[0].cost_usd, 114.0));
}

#[test]
fn a_parent_running_across_midnight_stays_the_root() {
    let parent = running("parent", OPUS, utc("2026-11-29T23:59:30Z"), 2);
    let child = opencode_running("ses_child", utc("2026-11-30T00:00:30Z"), 3);
    let snapshot = linked_in(
        &[parent, child],
        &child_of_parent(),
        "2026-11-30T00:01:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "parent");
    let (_, total, count) = running_collapse(&snapshot);
    assert_eq!(count, 2);
    assert!(within(total, 5.0));
}

#[test]
fn a_parent_active_exactly_at_the_seven_day_start_is_a_root() {
    let parent = finished("parent", OPUS, utc("2026-11-26T00:00:00Z"), 2);
    let child = opencode_finished("ses_child", utc("2026-12-02T11:00:00Z"), 3);
    let snapshot = linked_in(
        &[parent, child],
        &child_of_parent(),
        "2026-12-02T12:00:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert_eq!(snapshot.rows[0].name, "parent");
    assert!(within(snapshot.rows[0].cost_usd, 5.0));
}

#[test]
fn a_child_from_the_seven_day_start_folds_into_a_today_parent() {
    let parent = finished("parent", OPUS, utc("2026-12-02T11:00:00Z"), 2);
    let child = opencode_finished("ses_child", utc("2026-11-26T00:00:00Z"), 40);
    let snapshot = linked_in(
        &[parent, child],
        &child_of_parent(),
        "2026-12-02T12:00:00Z",
        Period::Days7,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    assert!(
        within(snapshot.rows[0].cost_usd, 42.0),
        "{:?}",
        snapshot.rows
    );
}

fn long_chain(length: usize, closed: bool) -> (Vec<Session>, Vec<SessionLink>) {
    let sessions = (0..length)
        .map(|n| {
            finished(
                &format!("c{n}"),
                OPUS,
                utc("2026-12-02T06:00:00Z") + TimeDelta::seconds(n as i64),
                1,
            )
        })
        .collect();
    let mut links: Vec<SessionLink> = (1..length)
        .map(|n| {
            link(
                (Provider::Claude, &format!("c{n}")),
                (Provider::Claude, &format!("c{}", n - 1)),
            )
        })
        .collect();
    if closed {
        links.push(link(
            (Provider::Claude, "c0"),
            (Provider::Claude, &format!("c{}", length - 1)),
        ));
    }
    (sessions, links)
}

fn timed_single_row(sessions: &[Session], links: &[SessionLink], label: &str) {
    let started = std::time::Instant::now();
    let snapshot = linked(sessions, links, "2026-12-02T12:00:00Z");
    eprintln!("{label}: {:?}", started.elapsed());
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].name, "c0");
    assert!(within(snapshot.rows[0].cost_usd, sessions.len() as f64));
}

#[test]
fn a_ten_thousand_long_chain_builds_one_row() {
    let (sessions, links) = long_chain(10_000, false);
    timed_single_row(&sessions, &links, "chain of 10 000");
}

#[test]
fn a_ten_thousand_ring_builds_one_row() {
    let (sessions, links) = long_chain(10_000, true);
    timed_single_row(&sessions, &links, "ring of 10 000");
}
