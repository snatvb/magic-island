use super::*;

#[test]
fn a_thread_row_sums_its_members_tokens_and_keeps_its_cost() {
    let parent = finished("parent", OPUS, utc("2026-11-30T10:00:00Z"), 2);
    let worker = finished("worker", OPUS, utc("2026-11-30T10:05:00Z"), 1);
    let links = [link(
        (Provider::Claude, "worker"),
        (Provider::Claude, "parent"),
    )];
    let snapshot = linked(&[parent, worker], &links, "2026-11-30T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1);
    assert!(
        within(snapshot.rows[0].cost_usd, 3.0),
        "{:?}",
        snapshot.rows[0].cost_usd
    );
    assert_eq!(snapshot.rows[0].tokens, 3_000_000);
}

#[test]
fn a_subagent_child_row_shows_its_own_tokens_and_the_parent_counts_them() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
    let mut parent_script = Script::default();
    push_subagent(
        &mut parent,
        &mut parent_script,
        "agent-a1",
        [
            Step::Prompt {
                at: now - TimeDelta::minutes(2),
            },
            assistant(
                utc("2026-12-02T11:59:00Z"),
                "msg_sub",
                OPUS,
                false,
                dollars(3),
            ),
        ],
    );
    let snapshot = snapshot_reads(
        &[parent],
        "2026-12-02T12:00:00Z",
        Period::Days7,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert!(
        within(snapshot.rows[0].cost_usd, 5.0),
        "{:?}",
        snapshot.rows[0].cost_usd
    );
    assert_eq!(snapshot.rows[0].tokens, 5_000_000);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].tokens, 3_000_000);
}

#[test]
fn a_subagent_child_row_follows_the_cache_reads_choice() {
    let now = utc("2026-12-02T12:00:00Z");
    for (cache_reads, expected) in [
        (CacheReads::Counted, PROCESSED),
        (CacheReads::Skipped, WORK),
    ] {
        let mut parent = finished("parent", OPUS, utc("2026-12-02T11:50:00Z"), 2);
        push_subagent(
            &mut parent,
            &mut Script::default(),
            "agent-a1",
            [
                Step::Prompt {
                    at: now - TimeDelta::minutes(2),
                },
                answer(
                    now - TimeDelta::minutes(1),
                    "msg_sub",
                    tokens(500, 0, 1_000_000, 5_000, 5_000),
                ),
            ],
        );
        let snapshot = snapshot_reads(
            &[parent],
            "2026-12-02T12:00:00Z",
            Period::Today,
            cache_reads,
            ShareWindow::Off,
        );
        let children = &snapshot.rows[0].children;
        assert_eq!(children.len(), 1, "{children:?}");
        assert_eq!(children[0].tokens, expected, "{cache_reads:?}");
    }
}

#[test]
fn a_running_thread_member_child_row_shows_its_own_tokens() {
    let parent = finished("parent", OPUS, utc("2026-11-30T10:00:00Z"), 2);
    let worker = running("worker", OPUS, utc("2026-11-30T11:59:00Z"), 1);
    let links = [link(
        (Provider::Claude, "worker"),
        (Provider::Claude, "parent"),
    )];
    let snapshot = linked(&[parent, worker], &links, "2026-11-30T12:00:00Z");
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    let children = &snapshot.rows[0].children;
    let worker = children
        .iter()
        .find(|child| child.id == "worker")
        .expect("the worker child row");
    assert_eq!(worker.tokens, 1_000_000);
}

#[test]
fn a_busy_opencode_sub_session_child_row_shows_only_its_own_tokens() {
    let now = utc("2026-12-02T12:00:00Z");
    let mut session = Session::new(Provider::OpenCode, "ses_main".to_string());
    let mut script = Script::default();
    push(
        &mut session,
        &mut script,
        [
            Step::Prompt {
                at: now - TimeDelta::minutes(2),
            },
            answer(
                now - TimeDelta::seconds(20),
                "msg_0",
                tokens(700, 0, 0, 0, 0),
            ),
            answer(
                now - TimeDelta::seconds(10),
                "msg_1",
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
        ],
    );
    session.apply_event(SessionEvent::SubSessionAnswer {
        child: "ses_c1".to_string(),
        key: "msg_1".to_string(),
    });
    session.apply_event(SessionEvent::Turn {
        lane: Lane::Child("ses_c1".to_string()),
        event: TurnEvent::Open(now - TimeDelta::seconds(40)),
    });
    let snapshot = snapshot_reads(
        &[session],
        "2026-12-02T12:00:00Z",
        Period::Today,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1, "{:?}", snapshot.rows);
    let children = &snapshot.rows[0].children;
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!(children[0].id, "ses_main/ses_c1");
    assert_eq!(children[0].tokens, PROCESSED);
}
