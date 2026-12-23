use super::*;

#[test]
fn model_sets_join_in_set_order_and_dash_when_empty() {
    let mut snapshot = empty_snapshot();
    snapshot.unpriced_models = BTreeSet::from(["b".to_string(), "a".to_string()]);
    snapshot.models_seen = BTreeSet::from(["c".to_string()]);
    let text = dump(&snapshot);
    assert!(text.contains("unpriced a,b\n"), "{text}");
    assert!(text.contains("seen c\n"), "{text}");
}

#[test]
fn shares_print_their_order_and_money_after_the_week_line() {
    let mut snapshot = empty_snapshot();
    snapshot.week_models = vec![
        Share {
            label: "opus".to_string(),
            provider: Provider::Claude,
            usd: 6.0,
            tokens: 6_400_000,
        },
        Share {
            label: "sonnet".to_string(),
            provider: Provider::Claude,
            usd: 1.0,
            tokens: 250_000,
        },
    ];
    snapshot.week_agents = vec![Share {
        label: "Claude".to_string(),
        provider: Provider::Claude,
        usd: 7.0,
        tokens: 6_600_000,
    }];
    let text = dump(&snapshot);
    assert!(
        text.contains(
            "week $0.00\nmonth —\nmodels opus=$6.00,sonnet=$1.00\nagents Claude=$7.00\nmodel_tokens opus=6.4M,sonnet=250k\nagent_tokens Claude=6.6M\nunpriced -\n"
        ),
        "{text}"
    );
}

#[test]
fn token_share_lines_sort_by_tokens_and_leave_out_the_zero_token_shares() {
    let mut snapshot = empty_snapshot();
    snapshot.week_models = vec![
        Share {
            label: "opus".to_string(),
            provider: Provider::Claude,
            usd: 9.0,
            tokens: 100,
        },
        Share {
            label: "sonnet".to_string(),
            provider: Provider::Claude,
            usd: 1.0,
            tokens: 5_000,
        },
        Share {
            label: "free".to_string(),
            provider: Provider::Claude,
            usd: 0.0,
            tokens: 0,
        },
    ];
    let text = dump(&snapshot);
    assert!(
        text.contains("model_tokens sonnet=5.0k,opus=100\n"),
        "{text}"
    );
    assert!(text.contains("agent_tokens -\n"), "{text}");
}

#[test]
fn the_money_lines_leave_out_models_that_cost_nothing_while_the_token_lines_keep_them() {
    let mut snapshot = empty_snapshot();
    snapshot.week_models = vec![
        Share {
            label: "opus".to_string(),
            provider: Provider::Claude,
            usd: 6.0,
            tokens: 1_000,
        },
        Share {
            label: "qwen".to_string(),
            provider: Provider::OpenCode,
            usd: 0.0,
            tokens: 9_000,
        },
    ];
    snapshot.week_agents = vec![
        Share {
            label: "Claude".to_string(),
            provider: Provider::Claude,
            usd: 6.0,
            tokens: 10_000,
        },
        Share {
            label: "OpenCode".to_string(),
            provider: Provider::OpenCode,
            usd: 0.0,
            tokens: 1_000,
        },
    ];
    let text = dump(&snapshot);
    assert!(text.contains("models opus=$6.00\n"), "{text}");
    assert!(text.contains("agents Claude=$6.00\n"), "{text}");
    assert!(
        text.contains("model_tokens qwen=9.0k,opus=1.0k\n"),
        "{text}"
    );
    assert!(
        text.contains("agent_tokens Claude=10k,OpenCode=1.0k\n"),
        "{text}"
    );
}

#[test]
fn the_month_line_shows_the_ledger_sum_or_a_dash() {
    let mut known = empty_snapshot();
    known.month_usd = Some(12345.674);
    known.month_models = vec![Share {
        label: "opus".to_string(),
        provider: Provider::Claude,
        usd: 12345.674,
        tokens: 1_000_000,
    }];
    known.month_agents = vec![Share {
        label: "Claude".to_string(),
        provider: Provider::Claude,
        usd: 12345.674,
        tokens: 1_000_000,
    }];
    let text = dump(&known);
    assert!(
        text.contains("week $0.00\nmonth $12345.67\nmodels -\n"),
        "{text}"
    );
    let mut unknown = empty_snapshot();
    unknown.month_models = vec![Share {
        label: "opus".to_string(),
        provider: Provider::Claude,
        usd: 3.0,
        tokens: 1,
    }];
    let text = dump(&unknown);
    assert!(text.contains("week $0.00\nmonth —\n"), "{text}");
}

#[test]
fn the_month_line_follows_the_week_line_in_the_documented_order() {
    let mut snapshot = empty_snapshot();
    snapshot.today_usd = 4.50;
    snapshot.week_usd = 6.50;
    snapshot.month_usd = Some(40.0);
    let text = dump(&snapshot);
    assert!(
        text.contains("today $4.50\nweek $6.50\nmonth $40.00\nmodels -\n"),
        "{text}"
    );
}
