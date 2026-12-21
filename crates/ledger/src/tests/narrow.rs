use super::*;

fn row(provider: Provider, session: &str) -> LedgerRow {
    LedgerRow {
        provider,
        session: session.to_string(),
        model: OPUS.to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: usage(1, 1),
        unreported: TokenUsage::default(),
        reported_usd: 0.5,
    }
}

fn session(provider: Provider, id: &str) -> LedgerSession {
    LedgerSession {
        provider,
        id: id.to_string(),
        name: id.to_string(),
        model: None,
        last_activity: None,
        hidden: false,
    }
}

#[test]
fn a_narrowed_ledger_keeps_only_the_kept_providers_rows_and_sessions_on_the_same_days() {
    let start = utc("2026-11-30T00:00:00Z");
    let end = utc("2026-12-01T00:00:00Z");
    let mixed = LedgerDay {
        start,
        end,
        rows: vec![row(Provider::Claude, "c1"), row(Provider::OpenCode, "o1")],
        absent: BTreeSet::from([Provider::Codex]),
        sessions: vec![
            session(Provider::Claude, "c1"),
            session(Provider::OpenCode, "o1"),
        ],
    };
    let only_opencode = LedgerDay {
        start: end,
        end: utc("2026-12-02T00:00:00Z"),
        rows: vec![row(Provider::OpenCode, "o2")],
        absent: BTreeSet::new(),
        sessions: vec![session(Provider::OpenCode, "o2")],
    };
    let mut ledger = Ledger::new(
        BTreeMap::from([(OPUS.to_string(), 5)]),
        vec!["p".to_string()],
    );
    ledger.insert(naive(2026, 11, 30), mixed);
    ledger.insert(naive(2026, 12, 1), only_opencode);

    let narrowed = ledger.only(|provider| provider == Provider::Claude);

    assert_eq!(narrowed.tiers, ledger.tiers);
    assert_eq!(narrowed.filters, ledger.filters);
    assert_eq!(
        narrowed.days.keys().collect::<Vec<_>>(),
        ledger.days.keys().collect::<Vec<_>>()
    );
    let first = &narrowed.days[&naive(2026, 11, 30)];
    assert_eq!((first.start, first.end), (start, end));
    assert_eq!(first.rows, vec![row(Provider::Claude, "c1")]);
    assert_eq!(first.sessions, vec![session(Provider::Claude, "c1")]);
    assert_eq!(first.absent, BTreeSet::from([Provider::Codex]));
    let second = &narrowed.days[&naive(2026, 12, 1)];
    assert!(second.rows.is_empty(), "{:?}", second.rows);
    assert!(second.sessions.is_empty(), "{:?}", second.sessions);
}
