use magic_island_domain::limits::LimitKind;
use magic_island_domain::period::Period;
use magic_island_domain::session::Provider;
use magic_island_island::{
    Collapsed, IslandSnapshot, LimitGroup, LimitRing, LimitRings, SessionRow, Share,
};

use crate::fixtures::{
    NOW_MILLIS, at, full_snapshot, idle_snapshot, merged, share, share_of, words,
};

fn merged_with(own: &IslandSnapshot, peers: &[IslandSnapshot]) -> IslandSnapshot {
    let names = ["laptop", "desktop", "server"];
    merged(own, names.into_iter().zip(peers))
}

fn beside_an_idle_laptop() -> IslandSnapshot {
    merged_with(&idle_snapshot(), &[idle_snapshot()])
}

fn collapsed(collapsed: Collapsed) -> IslandSnapshot {
    IslandSnapshot {
        collapsed,
        ..idle_snapshot()
    }
}

fn running(providers: &[Provider], total_usd: f64, count: usize) -> Collapsed {
    Collapsed::Running {
        providers: providers.to_vec(),
        total_usd,
        count,
    }
}

fn idle(usd: Option<f64>) -> Collapsed {
    Collapsed::Idle { usd }
}

fn running_row(id: &str, cost_usd: f64) -> SessionRow {
    SessionRow {
        cost_usd,
        running_since: Some(at(NOW_MILLIS)),
        last_activity: Some(at(NOW_MILLIS)),
        ..SessionRow::new(Provider::Claude, id)
    }
}

fn with_rows(rows: Vec<SessionRow>) -> IslandSnapshot {
    IslandSnapshot {
        rows,
        ..idle_snapshot()
    }
}

fn ids(rows: &[SessionRow]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

fn limited_snapshot(provider: Provider, used_percent: f64) -> IslandSnapshot {
    IslandSnapshot {
        limit_groups: vec![LimitGroup::new(provider, Vec::new())],
        rings: LimitRings {
            week: Some(LimitRing {
                kind: LimitKind::SevenDay,
                used_percent,
                time_left_percent: 60.0,
            }),
            ..LimitRings::default()
        },
        ..full_snapshot()
    }
}

mod machines;

#[test]
fn without_peers_the_own_snapshot_is_unchanged() {
    for own in [
        idle_snapshot(),
        full_snapshot(),
        limited_snapshot(Provider::Claude, 40.0),
    ] {
        assert_eq!(merged_with(&own, &[]), own);
    }
}

#[test]
fn today_and_week_add_up_and_month_needs_every_machine() {
    let spent = |today_usd, week_usd, month_usd| IslandSnapshot {
        today_usd,
        week_usd,
        month_usd,
        ..idle_snapshot()
    };
    let own = spent(1.0, 10.0, Some(100.0));
    for (peers, month_usd) in [
        (
            [spent(2.0, 20.0, Some(200.0)), spent(4.0, 40.0, Some(400.0))],
            Some(700.0),
        ),
        (
            [spent(2.0, 20.0, Some(200.0)), spent(4.0, 40.0, None)],
            None,
        ),
    ] {
        let total = merged_with(&own, &peers);
        assert_eq!(
            (total.today_usd, total.week_usd, total.month_usd),
            (7.0, 70.0, month_usd)
        );
    }
    let own_unknown = merged_with(&spent(1.0, 10.0, None), &[own]);
    assert_eq!(own_unknown.month_usd, None);
}

#[test]
fn speeds_add_up_over_the_machines_that_know_them() {
    let fast = |live_tokens_per_second, combined| IslandSnapshot {
        live_tokens_per_second,
        combined,
        ..idle_snapshot()
    };
    for (own, peer, expected) in [
        ((None, None), (None, None), (None, None)),
        (
            (None, Some(7.0)),
            (Some(40.0), None),
            (Some(40.0), Some(7.0)),
        ),
        (
            (Some(1.0), Some(2.0)),
            (Some(40.0), Some(50.0)),
            (Some(41.0), Some(52.0)),
        ),
    ] {
        let total = merged_with(&fast(own.0, own.1), &[fast(peer.0, peer.1)]);
        assert_eq!((total.live_tokens_per_second, total.combined), expected);
    }
}

#[test]
fn every_share_list_adds_up_by_label_and_is_ordered_by_dollars() {
    let lists: [fn(&mut IslandSnapshot) -> &mut Vec<Share>; 6] = [
        |snapshot| &mut snapshot.today_models,
        |snapshot| &mut snapshot.today_agents,
        |snapshot| &mut snapshot.week_models,
        |snapshot| &mut snapshot.week_agents,
        |snapshot| &mut snapshot.month_models,
        |snapshot| &mut snapshot.month_agents,
    ];
    for (index, list) in lists.into_iter().enumerate() {
        let mut own = idle_snapshot();
        *list(&mut own) = vec![share("both", 4.0, 40), share("own", 1.0, 10)];
        let mut peer = idle_snapshot();
        *list(&mut peer) = vec![
            share("peer", 3.0, 30),
            share("both", 2.0, 20),
            share("empty", 0.0, 0),
        ];
        let mut expected = beside_an_idle_laptop();
        *list(&mut expected) = vec![
            share("both", 6.0, 60),
            share("peer", 3.0, 30),
            share("own", 1.0, 10),
        ];
        assert_eq!(merged_with(&own, &[peer]), expected, "list {index}");
    }
}

#[test]
fn shares_add_up_per_agent_and_equal_dollars_are_ordered_by_label_then_agent() {
    let mut own = idle_snapshot();
    own.today_models = vec![
        share_of(Provider::Claude, "opus", 1.0, 10),
        share_of(Provider::OpenCode, "opus", 4.0, 40),
    ];
    let mut peer = idle_snapshot();
    peer.today_models = vec![
        share_of(Provider::Claude, "opus", 3.0, 30),
        share_of(Provider::OpenCode, "gpt", 4.0, 1),
    ];
    let mut expected = beside_an_idle_laptop();
    expected.today_models = vec![
        share_of(Provider::OpenCode, "gpt", 4.0, 1),
        share_of(Provider::Claude, "opus", 4.0, 40),
        share_of(Provider::OpenCode, "opus", 4.0, 40),
    ];
    assert_eq!(merged_with(&own, &[peer]), expected);
}

#[test]
fn the_pill_adds_up_the_running_machines_or_else_the_idle_ones() {
    use Provider::{Claude, Codex, OpenCode};
    for (own, peers, expected) in [
        (
            idle(Some(9.0)),
            vec![running(&[Codex], 2.0, 1), idle(Some(5.0))],
            running(&[Codex], 2.0, 1),
        ),
        (
            running(&[Codex], 2.0, 1),
            vec![idle(None)],
            running(&[Codex], 2.0, 1),
        ),
        (
            running(&[Codex], 1.0, 1),
            vec![running(&[Claude, Codex], 2.0, 2)],
            running(&[Claude, Codex], 3.0, 3),
        ),
        (
            running(&[Codex], 1.0, 1),
            vec![running(&[OpenCode], 2.0, 2), running(&[Claude], 4.0, 4)],
            running(&[Claude, OpenCode, Codex], 7.0, 7),
        ),
        (
            idle(Some(1.0)),
            vec![idle(Some(2.0)), idle(Some(4.0))],
            idle(Some(7.0)),
        ),
        (
            idle(Some(1.0)),
            vec![idle(None), idle(Some(4.0))],
            idle(None),
        ),
        (idle(None), vec![idle(Some(4.0))], idle(None)),
    ] {
        let peers: Vec<IslandSnapshot> = peers.into_iter().map(collapsed).collect();
        let own = collapsed(own);
        assert_eq!(
            merged_with(&own, &peers).collapsed,
            expected,
            "{:?}",
            own.collapsed
        );
    }
}

#[test]
fn the_eight_most_expensive_running_rows_of_all_machines_are_kept() {
    let rows = |costs: [f64; 5]| {
        with_rows(
            costs
                .into_iter()
                .map(|cost| running_row(&format!("${cost}"), cost))
                .collect(),
        )
    };
    let own = rows([10.0, 8.0, 6.0, 4.0, 2.0]);
    let peer = rows([9.0, 7.0, 5.0, 3.0, 1.0]);
    assert_eq!(
        ids(&merged_with(&own, &[peer]).rows),
        [
            "$10",
            "laptop/$9",
            "$8",
            "laptop/$7",
            "$6",
            "laptop/$5",
            "$4",
            "laptop/$3",
        ]
    );
}

#[test]
fn a_running_row_of_a_peer_stands_before_a_newer_idle_own_row() {
    let own = with_rows(vec![SessionRow {
        last_activity: Some(at(NOW_MILLIS + 60_000)),
        ..SessionRow::new(Provider::Claude, "idle")
    }]);
    let peer = with_rows(vec![running_row("running", 0.0)]);
    assert_eq!(
        ids(&merged_with(&own, &[peer]).rows),
        ["laptop/running", "idle"]
    );
}

#[test]
fn the_same_row_id_on_every_machine_stays_distinct() {
    let same = with_rows(vec![running_row("same", 1.0)]);
    assert_eq!(
        ids(&merged_with(&same, &[same.clone(), same.clone()]).rows),
        ["same", "laptop/same", "desktop/same"]
    );
}

#[test]
fn a_peer_row_is_changed_only_in_its_ids_and_machine_on_every_level() {
    let tree = |machine: Option<&str>, root: &str, child: &str, grandchild: &str| {
        let named = |id: &str, name: &str, children| SessionRow {
            id: id.to_string(),
            name: name.to_string(),
            model: "Opus".to_string(),
            tokens: 7,
            tokens_per_second: Some(3.5),
            machine: machine.map(str::to_string),
            children,
            ..running_row(id, 2.5)
        };
        let youngest = named(grandchild, "Youngest", Vec::new());
        let middle = named(child, "Middle", vec![youngest]);
        with_rows(vec![named(root, "Oldest", vec![middle])])
    };
    let peer = tree(None, "root", "root/child", "deep");
    let expected = tree(
        Some("laptop"),
        "laptop/root",
        "laptop/root/child",
        "laptop/deep",
    );
    assert_eq!(merged_with(&idle_snapshot(), &[peer]).rows, expected.rows);
}

#[test]
fn model_names_of_all_machines_are_united() {
    let named = |unpriced: &[&str], seen: &[&str], reported: &[&str]| IslandSnapshot {
        unpriced_models: words(unpriced),
        models_seen: words(seen),
        reported_models: words(reported),
        ..idle_snapshot()
    };
    let own = named(&["u1", "u2"], &["s1"], &["r1"]);
    let peer = named(&["u2", "u3"], &["s2"], &["r2"]);
    assert_eq!(
        merged_with(&own, &[peer]),
        IslandSnapshot {
            machines: beside_an_idle_laptop().machines,
            ..named(&["u1", "u2", "u3"], &["s1", "s2"], &["r1", "r2"])
        }
    );
}

#[test]
fn limits_and_period_stay_own() {
    let peer = IslandSnapshot {
        period: Period::Days30,
        ..limited_snapshot(Provider::Codex, 90.0)
    };
    for own in [idle_snapshot(), limited_snapshot(Provider::Claude, 40.0)] {
        let total = merged_with(&own, std::slice::from_ref(&peer));
        assert_eq!(total.limit_groups, own.limit_groups);
        assert_eq!(total.rings, own.rings);
        assert_eq!(total.period, own.period);
    }
}

#[test]
fn the_order_of_peers_does_not_change_the_result() {
    let machine = |usd: f64, provider| IslandSnapshot {
        collapsed: running(&[provider], usd, 1),
        live_tokens_per_second: Some(usd),
        combined: Some(usd),
        rows: vec![running_row("row", usd)],
        today_usd: usd,
        week_usd: usd,
        month_usd: Some(usd),
        today_models: vec![share("model", usd, 1)],
        ..idle_snapshot()
    };
    let own = machine(0.3, Provider::Codex);
    let laptop = machine(0.1, Provider::OpenCode);
    let desktop = machine(0.2, Provider::Claude);
    assert_eq!(
        merged(&own, [("laptop", &laptop), ("desktop", &desktop)]),
        merged(&own, [("desktop", &desktop), ("laptop", &laptop)])
    );
}

#[test]
fn counts_too_large_to_add_stop_at_the_maximum() {
    let own = IslandSnapshot {
        today_models: vec![share("model", 1.0, 1)],
        ..collapsed(running(&[Provider::Claude], 1.0, 1))
    };
    let peer = IslandSnapshot {
        today_models: vec![share("model", 1.0, u64::MAX)],
        ..collapsed(running(&[Provider::Claude], 1.0, usize::MAX))
    };
    let total = merged_with(&own, &[peer]);
    assert_eq!(
        total.collapsed,
        running(&[Provider::Claude], 2.0, usize::MAX)
    );
    assert_eq!(total.today_models, [share("model", 2.0, u64::MAX)]);
}
