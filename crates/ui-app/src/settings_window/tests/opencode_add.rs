use super::*;
use magic_island_domain::period::Period;
use magic_island_island::{SnapshotInput, SnapshotLimits};
use magic_island_ledger::Memory;
use magic_island_pricing::CacheReads;

fn panel_now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-25T10:05:00Z")
        .expect("valid timestamp")
        .with_timezone(&Utc)
}

fn opencode_answer(model: &str, id: &str, reported: f64) -> OpenCodeAnswer {
    OpenCodeAnswer {
        session_id: "s1".to_string(),
        message_id: id.to_string(),
        at: panel_now(),
        completed: Some(panel_now()),
        model: model.to_string(),
        usage: TokenUsage {
            output: 1_000_000,
            ..TokenUsage::default()
        },
        reported_cost: reported,
        aborted: false,
    }
}

fn island_snapshot(answers: &[OpenCodeAnswer], file: &Path) -> IslandSnapshot {
    let mut store = OpenCodeStore::default();
    for answer in answers {
        store.apply_answer(answer.clone());
    }
    let mut prices = PriceTable::embedded();
    prices.set_overrides(
        magic_island_store::load_settings(Some(file))
            .settings
            .prices,
    );
    build_snapshot(
        store.sessions(),
        SnapshotInput {
            links: &[],
            prices: &prices,
            limits: SnapshotLimits::default(),
            now: panel_now(),
            tz: &Utc,
            windows: SpeedWindows::default(),
            period: Period::default(),
            ledger: None,
            memory: Memory::empty(),
            cache_reads: CacheReads::default(),
        },
    )
}

fn within(cost: f64, expected: f64) -> bool {
    (cost - expected).abs() < 1e-6
}

fn panel_with(panel: &SettingsPanel, snapshot: IslandSnapshot) {
    *panel.latest.lock().unwrap() = Some(snapshot);
}

#[test]
fn adding_a_model_with_only_zeros_writes_nothing_and_the_typed_price_is_saved() {
    let scratch = Scratch::new("add-zeros");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    let before = std::fs::read_to_string(&path).unwrap();
    panel.add_model("openrouter/x");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let status = panel.status.borrow();
    assert_eq!(status.0, "Type the price for openrouter/x");
    assert!(status.1);
    drop(status);
    assert_eq!(events.try_iter().count(), 0);
    assert_eq!(
        panel
            .rows
            .borrow()
            .iter()
            .filter(|row| row.model == "openrouter/x")
            .count(),
        1
    );
    type_into(&panel, "openrouter/x", 0, "1.5");
    assert_eq!(
        custom_price(&prices_on_disk(&path)["openrouter/x"]).input,
        1.5
    );
    assert_eq!(panel.status.borrow().0, "✓ Saved");
    assert_eq!(events.try_iter().count(), 1);
}

#[test]
fn adding_a_model_the_table_knows_saves_it_and_says_so() {
    let scratch = Scratch::new("add-known");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    panel.add_model("claude-haiku-5-5");
    assert!(prices_on_disk(&path).contains_key("claude-haiku-5-5"));
    assert_eq!(panel.status.borrow().0, "✓ Saved");
}

#[test]
fn adding_a_model_to_an_unwritable_file_keeps_the_error_in_view() {
    let scratch = Scratch::new("add-broken");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &["claude-opus-5"]);
    panel.rebuild();
    std::fs::write(&path, "session_filters = 5\n").unwrap();
    panel.add_model("claude-haiku-5-5");
    let status = panel.status.borrow();
    assert!(status.0.starts_with("Not saved"), "{}", status.0);
    assert!(!status.1);
}

#[test]
fn a_model_added_by_hand_that_later_appears_in_opencode_data_is_priced_by_the_agent() {
    let scratch = Scratch::new("added-then-priced");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &[]);
    panel.rebuild();
    panel.add_model("gateway/new-model");
    assert_eq!(events.try_iter().count(), 0);
    let snapshot = island_snapshot(&[opencode_answer("gateway/new-model", "m1", 0.75)], &path);
    let today = snapshot.today_usd;
    panel_with(&panel, snapshot);
    panel.rebuild();
    let rows = panel.rows.borrow();
    let matching: Vec<_> = rows
        .iter()
        .filter(|row| row.model == "gateway/new-model")
        .collect();
    assert_eq!(matching.len(), 1);
    assert_eq!(matching[0].source, Source::BuiltIn);
    assert!(
        within(today, 0.75),
        "an added model of all zeros beat OpenCode's 0.75: {today}"
    );
    assert_eq!(matching[0].builtin, PRICED_BY_AGENT);
}

#[test]
fn a_model_the_agent_priced_with_my_price_is_not_labelled_priced_by_the_agent() {
    let scratch = Scratch::new("own-price-agent-priced");
    let path = scratch.file(
        "[prices.\"gateway/qwen3.8-flash-next\"]\ninput = 0.1\noutput = 0.2\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
    );
    let snapshot = island_snapshot(
        &[opencode_answer("gateway/qwen3.8-flash-next", "m1", 0.0)],
        &path,
    );
    assert!(
        snapshot.unpriced_models.is_empty(),
        "the snapshot drops a model that has my price"
    );
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel_with(&panel, snapshot);
    panel.rebuild();
    let rows = panel.rows.borrow();
    let row = rows
        .iter()
        .find(|row| row.model == "gateway/qwen3.8-flash-next")
        .expect("the row is present");
    assert_ne!(
        row.builtin, PRICED_BY_AGENT,
        "OpenCode reported no cost for this model, yet the row says the agent prices it"
    );
}

#[test]
fn a_claude_model_missing_from_the_table_with_my_price_is_not_labelled_priced_by_the_agent() {
    let scratch = Scratch::new("claude-own-price");
    let path = scratch.file(
        "[prices.\"claude-mystery-9\"]\ninput = 1.0\noutput = 2.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
    );
    let mut snapshot = island_snapshot(&[], &path);
    snapshot.models_seen.insert("claude-mystery-9".to_string());
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel_with(&panel, snapshot);
    panel.rebuild();
    let rows = panel.rows.borrow();
    let row = rows
        .iter()
        .find(|row| row.model == "claude-mystery-9")
        .expect("the row is present");
    assert_ne!(
        row.builtin, PRICED_BY_AGENT,
        "Claude Code never prices an answer"
    );
}

#[test]
fn switching_off_my_price_of_a_model_opencode_did_not_price_shows_what_a_reopen_shows() {
    let own = "[prices.\"gateway/team-model\"]\ninput = 0.5\noutput = 1.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n";
    let scratch = Scratch::new("k5d-relabel-off");
    let path = scratch.file(own);
    let answers = [opencode_answer("gateway/team-model", "m1", 0.0)];

    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel_with(&panel, island_snapshot(&answers, &path));
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    panel.choose_source(index as i32, PriceSource::BuiltIn);
    let relabelled_row = panel.rows.borrow()[index].clone();

    let (reopened, _events) = started_island(&path, Some(path.clone()), &[]);
    panel_with(&reopened, island_snapshot(&answers, &path));
    reopened.rebuild();
    let reopened_index = row_of(&reopened, "gateway/team-model");
    let fresh_row = reopened.rows.borrow()[reopened_index].clone();
    eprintln!(
        "k5d relabel off: after the switch {:?} (unpriced {}), after a reopen {:?} (unpriced {})",
        relabelled_row.builtin, relabelled_row.unpriced, fresh_row.builtin, fresh_row.unpriced
    );
    assert_eq!(
        (relabelled_row.builtin.clone(), relabelled_row.unpriced),
        (fresh_row.builtin.clone(), fresh_row.unpriced),
        "OpenCode reported $0 for this model: switching My price off must read as unpriced, like the reopened window"
    );
}

#[test]
fn switching_my_price_on_at_zero_for_an_agent_priced_model_saves_the_zero_price() {
    let scratch = Scratch::new("zero-own");
    let path = scratch.file("session_filters = []\n");
    let (panel, events) = started_island(&path, Some(path.clone()), &[]);
    panel_with(
        &panel,
        island_snapshot(&[opencode_answer("gateway/team-model", "m1", 0.75)], &path),
    );
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    panel.choose_source(index as i32, PriceSource::Custom);
    let on_disk = prices_on_disk(&path);
    assert!(
        on_disk.contains_key("gateway/team-model"),
        "My price switched on at $0 saved nothing: {}",
        std::fs::read_to_string(&path).unwrap()
    );
    assert_eq!(
        on_disk["gateway/team-model"],
        price(0.0, 0.0, 0.0, 0.0, 0.0).into()
    );
    assert_eq!(panel.status.borrow().0, "✓ Saved");
    assert_eq!(events.try_iter().count(), 1);
    panel.rebuild();
    assert!(
        matches!(
            panel.rows.borrow()[row_of(&panel, "gateway/team-model")].source,
            Source::Custom { .. }
        ),
        "the switch is off after the window reopened"
    );
    let today =
        island_snapshot(&[opencode_answer("gateway/team-model", "m1", 0.75)], &path).today_usd;
    assert!(
        within(today, 0.0),
        "the island still counts the agent's price: {today}"
    );
}

#[test]
fn switching_my_price_off_replaces_the_own_price_subtitle() {
    let scratch = Scratch::new("subtitle-off");
    let path = scratch.file(
        "[prices.\"gateway/team-model\"]\ninput = 0.5\noutput = 1.0\ncache_read = 0.0\ncache_write_5m = 0.0\ncache_write_1h = 0.0\n",
    );
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel_with(
        &panel,
        island_snapshot(&[opencode_answer("gateway/team-model", "m1", 0.0)], &path),
    );
    panel.rebuild();
    let index = row_of(&panel, "gateway/team-model");
    assert!(
        panel.rows.borrow()[index].builtin.starts_with("My price:"),
        "the row must start with the own price"
    );
    panel.choose_source(index as i32, PriceSource::BuiltIn);
    let after = panel.rows.borrow()[index].clone();
    assert!(
        !after.builtin.starts_with("My price"),
        "the switch is off and the price is removed from the file, yet the subtitle still reads {:?}",
        after.builtin
    );
    assert_eq!(after.source, Source::BuiltIn);
    panel.choose_source(index as i32, PriceSource::Custom);
    let back = panel.rows.borrow()[index].clone();
    assert_eq!(
        back.builtin, "My price: $0 input · $0 output",
        "switching the price back on did not restart from the built-in values"
    );
}

#[test]
fn a_refused_add_leaves_no_stale_status_for_the_next_add() {
    let scratch = Scratch::new("add-status");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.rebuild();
    panel.add_model("gateway/a");
    panel.add_model("gateway/a");
    assert_eq!(panel.status.borrow().0, "gateway/a is already in the list");
    panel.add_model("gateway/b");
    assert_eq!(
        panel.status.borrow().0,
        "Type the price for gateway/b",
        "the new row gateway/b was added, but the status still talks about gateway/a"
    );
    assert!(panel.status.borrow().1);
}

#[test]
fn an_added_row_switched_off_and_on_again_saves_the_zero_price() {
    let scratch = Scratch::new("add-toggle-zero");
    let path = scratch.file("session_filters = []\n");
    let (panel, _events) = started_island(&path, Some(path.clone()), &[]);
    panel.rebuild();
    panel.add_model("openrouter/x");
    let index = row_of(&panel, "openrouter/x");
    panel.choose_source(index as i32, PriceSource::BuiltIn);
    assert!(!prices_on_disk(&path).contains_key("openrouter/x"));
    panel.choose_source(index as i32, PriceSource::Custom);
    assert!(
        prices_on_disk(&path).contains_key("openrouter/x"),
        "My price is switched on at $0 and nothing was saved: {}",
        std::fs::read_to_string(&path).unwrap()
    );
}
