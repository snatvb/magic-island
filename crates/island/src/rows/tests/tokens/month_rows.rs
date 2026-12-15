use super::*;

#[test]
fn a_cold_month_row_shows_ledger_tokens_for_both_cache_reads_choices() {
    let ghost = session_with(
        "ghost",
        &[(
            utc("2026-12-01T12:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    for (cache_reads, expected) in [
        (CacheReads::Counted, PROCESSED),
        (CacheReads::Skipped, WORK),
    ] {
        let ledger = full_ledger(std::slice::from_ref(&ghost), "2026-12-02T12:00:00Z");
        let snapshot = ledgered_reads(
            &[],
            Some(&ledger),
            Memory {
                since: utc("2026-12-01T00:00:00Z"),
                whole: true,
            },
            "2026-12-02T12:00:00Z",
            Period::Days30,
            cache_reads,
        );
        assert_eq!(snapshot.rows.len(), 1, "{cache_reads:?}");
        assert_eq!(row(&snapshot, "ghost").tokens, expected, "{cache_reads:?}");
    }
}

#[test]
fn a_month_row_sums_its_ledger_rows_of_two_days() {
    let ghost = session_with(
        "ghost",
        &[
            (
                utc("2026-12-01T12:00:00Z"),
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
            (
                utc("2026-11-29T12:00:00Z"),
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            ),
        ],
    );
    let ledger = full_ledger(std::slice::from_ref(&ghost), "2026-12-02T12:00:00Z");
    let snapshot = ledgered_reads(
        &[],
        Some(&ledger),
        Memory {
            since: utc("2026-11-29T00:00:00Z"),
            whole: true,
        },
        "2026-12-02T12:00:00Z",
        Period::Days30,
        CacheReads::Counted,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(row(&snapshot, "ghost").tokens, 2 * PROCESSED);
}

#[test]
fn month_rows_keep_their_tokens_per_provider_when_ids_repeat() {
    let ledger_row = |provider: Provider, usage: TokenUsage| LedgerRow {
        provider,
        session: "dup".to_string(),
        model: OPUS.to_string(),
        speed: Speed::Standard,
        long_context: false,
        tokens: usage,
        unreported: TokenUsage::default(),
        reported_usd: 0.0,
    };
    let ledger_session = |provider: Provider| LedgerSession {
        provider,
        id: "dup".to_string(),
        name: "dup".to_string(),
        model: Some("opus".to_string()),
        last_activity: Some(utc("2026-12-01T12:00:00Z")),
        hidden: false,
    };
    let mut ledger = full_ledger(&[], "2026-12-02T12:00:00Z");
    ledger.insert(
        utc("2026-12-01T12:00:00Z").date_naive(),
        LedgerDay {
            start: utc("2026-12-01T00:00:00Z"),
            end: utc("2026-12-02T00:00:00Z"),
            rows: vec![
                ledger_row(Provider::Claude, tokens(500, 0, 1_000_000, 5_000, 5_000)),
                ledger_row(Provider::OpenCode, tokens(700, 0, 0, 0, 0)),
            ],
            absent: BTreeSet::new(),
            sessions: vec![
                ledger_session(Provider::Claude),
                ledger_session(Provider::OpenCode),
            ],
        },
    );
    let snapshot = ledgered_reads(
        &[],
        Some(&ledger),
        Memory {
            since: utc("2026-12-01T00:00:00Z"),
            whole: true,
        },
        "2026-12-02T12:00:00Z",
        Period::Days30,
        CacheReads::Counted,
    );
    assert_eq!(snapshot.rows.len(), 2, "{:?}", snapshot.rows);
    let claude = snapshot
        .rows
        .iter()
        .find(|r| r.provider == Provider::Claude)
        .expect("the Claude dup");
    let opencode = snapshot
        .rows
        .iter()
        .find(|r| r.provider == Provider::OpenCode)
        .expect("the OpenCode dup");
    assert_eq!(claude.tokens, PROCESSED);
    assert_eq!(opencode.tokens, 700);
}
