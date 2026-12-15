use super::*;

#[test]
fn a_row_counts_its_answer_tokens_with_cache_reads_when_they_are_counted() {
    let session = session_with(
        "s",
        &[(
            utc("2026-11-30T10:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let snapshot = snapshot_reads(
        &[session],
        "2026-11-30T12:00:00Z",
        Period::Days7,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].tokens, PROCESSED);
}

#[test]
fn a_row_counts_its_answer_tokens_without_cache_reads_when_they_are_skipped() {
    let session = session_with(
        "s",
        &[(
            utc("2026-11-30T10:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let snapshot = snapshot_reads(
        &[session],
        "2026-11-30T12:00:00Z",
        Period::Days7,
        CacheReads::Skipped,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].tokens, WORK);
}

#[test]
fn row_tokens_are_the_same_with_and_without_the_weigher() {
    for (cache_reads, expected) in [
        (CacheReads::Counted, PROCESSED),
        (CacheReads::Skipped, WORK),
    ] {
        for share_window in [ShareWindow::Off, ShareWindow::Week] {
            let session = session_with(
                "s",
                &[(
                    utc("2026-11-30T10:00:00Z"),
                    tokens(500, 0, 1_000_000, 5_000, 5_000),
                )],
            );
            let snapshot = snapshot_reads(
                &[session],
                "2026-11-30T12:00:00Z",
                Period::Days7,
                cache_reads,
                share_window,
            );
            assert_eq!(snapshot.rows.len(), 1, "{share_window:?}");
            assert_eq!(snapshot.rows[0].tokens, expected, "{share_window:?}");
        }
    }
}

#[test]
fn a_rows_tokens_match_the_share_oracle_of_every_period() {
    let session = session_with(
        "s",
        &[(
            utc("2026-11-30T10:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let sessions = [session];
    let now = "2026-11-30T12:00:00Z";
    for period in [Period::Today, Period::Hours24, Period::Days7] {
        let snapshot = snapshot_reads(
            &sessions,
            now,
            period,
            CacheReads::Counted,
            ShareWindow::Off,
        );
        assert_eq!(snapshot.rows.len(), 1, "{period:?}");
        let oracle = match period {
            Period::Today => token_sum(&snapshot.today_agents),
            _ => token_sum(&snapshot.week_agents),
        };
        assert_eq!(snapshot.rows[0].tokens, oracle, "{period:?}");
        assert_eq!(snapshot.rows[0].tokens, PROCESSED, "{period:?}");
    }
    let ledger = full_ledger(&sessions, now);
    let snapshot = month_snapshot(
        &sessions,
        Some(&ledger),
        Memory {
            since: utc("2026-11-30T00:00:00Z"),
            whole: true,
        },
        now,
    );
    assert_eq!(snapshot.rows.len(), 1);
    assert_eq!(snapshot.rows[0].tokens, token_sum(&snapshot.month_agents));
    assert_eq!(snapshot.rows[0].tokens, PROCESSED);
}

#[test]
fn an_answer_from_yesterday_counts_over_24h_but_not_over_today() {
    let answer = || {
        session_with(
            "night",
            &[(
                utc("2026-12-01T23:58:00Z"),
                tokens(500, 0, 1_000_000, 5_000, 5_000),
            )],
        )
    };
    let today = snapshot_reads(
        std::slice::from_ref(&answer()),
        "2026-12-02T00:03:00Z",
        Period::Today,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(today.rows.len(), 1);
    assert_eq!(row(&today, "night").tokens, 0);
    let day = snapshot_reads(
        std::slice::from_ref(&answer()),
        "2026-12-02T00:03:00Z",
        Period::Hours24,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(day.rows.len(), 1);
    assert_eq!(row(&day, "night").tokens, PROCESSED);
}

#[test]
fn an_answer_at_the_period_start_is_counted_and_one_second_earlier_is_not() {
    let exact = session_with(
        "exact",
        &[(
            utc("2026-12-02T00:00:00Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let earlier = session_with(
        "earlier",
        &[(
            utc("2026-12-01T23:59:59Z"),
            tokens(500, 0, 1_000_000, 5_000, 5_000),
        )],
    );
    let snapshot = snapshot_reads(
        &[exact, earlier],
        "2026-12-02T00:03:00Z",
        Period::Today,
        CacheReads::Counted,
        ShareWindow::Off,
    );
    assert_eq!(snapshot.rows.len(), 2);
    assert_eq!(row(&snapshot, "exact").tokens, PROCESSED);
    assert_eq!(row(&snapshot, "earlier").tokens, 0);
}
