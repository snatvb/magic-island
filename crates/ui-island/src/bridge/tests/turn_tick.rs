use super::*;

fn idle_row(name: &str) -> SessionRow {
    session_row(name, "sonnet", 1.0, None, Some(utc("2026-11-25T05:00:00Z")))
}

#[test]
fn an_expanded_island_with_a_running_row_needs_a_tick() {
    let snapshot = snapshot_with_rows(vec![running_row("magic-island")]);
    assert!(needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn an_expanded_island_mixing_running_and_idle_rows_needs_a_tick() {
    let snapshot = snapshot_with_rows(vec![idle_row("old"), running_row("live")]);
    assert!(needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn an_expanded_island_without_running_rows_needs_no_tick() {
    let snapshot = snapshot_with_rows(vec![idle_row("old"), idle_row("older")]);
    assert!(!needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn an_expanded_island_without_rows_needs_no_tick() {
    let snapshot = snapshot_with_rows(Vec::new());
    assert!(!needs_turn_tick(Side::Expanded, &snapshot));
}

#[test]
fn a_collapsed_island_with_a_running_row_needs_no_tick() {
    let snapshot = snapshot_with_rows(vec![running_row("magic-island")]);
    assert!(!needs_turn_tick(Side::Collapsed, &snapshot));
}
