use super::*;

fn spent(usd: f64, tokens: u64) -> TypeSplit {
    TypeSplit {
        cost: CostByType {
            input: usd,
            ..CostByType::default()
        },
        tokens: TokenTotals {
            output: tokens,
            ..TokenTotals::default()
        },
    }
}

fn used(provider: Provider, usd: f64, processed_tokens: u64) -> ProviderUsage {
    ProviderUsage {
        provider,
        usd,
        processed_tokens,
        split: spent(usd, processed_tokens),
    }
}

fn model(provider: Provider, label: &str, usd: f64, processed_tokens: u64) -> ModelUsage {
    ModelUsage {
        label: label.to_string(),
        provider,
        usd,
        processed_tokens,
        split: spent(usd, processed_tokens),
    }
}

fn point(start: &str, zone_hours: i32, usd: Option<f64>) -> UsagePoint {
    let start = utc(start);
    UsagePoint {
        start,
        start_local: start.with_timezone(&tz(zone_hours)).naive_local(),
        providers: usd.map(|usd| vec![used(Provider::Claude, usd, 1)]),
    }
}

fn parts(period: UsagePeriod, points: Vec<UsagePoint>) -> UsageParts {
    UsageParts {
        period,
        complete: true,
        points,
        models: Vec::new(),
        cache_savings_usd: 0.0,
    }
}

fn frame_of(parts: &UsageParts) -> UsageReport {
    Totals::default().into_report(parts.period, parts.points.clone(), Vec::new(), true)
}

fn one_day(providers: Vec<ProviderUsage>, models: Vec<ModelUsage>) -> UsageParts {
    let mut day = point("2026-12-02T00:00:00Z", 0, None);
    day.providers = Some(providers);
    UsageParts {
        models,
        ..parts(UsagePeriod::Days7, vec![day])
    }
}

fn dollars(report: &UsageReport) -> Vec<Option<f64>> {
    let points = report.points.iter();
    points
        .map(|point| {
            let providers = point.providers.as_ref()?;
            Some(providers.iter().map(|used| used.usd).sum())
        })
        .collect()
}

fn hours_across_spring() -> UsageReport {
    let mut script = Script::default();
    let mut session = Session::new(Provider::Claude, "dst".to_string());
    for (at, id, usd) in [
        ("2026-03-28T21:30:00Z", "m1", 1),
        ("2026-03-28T22:30:00Z", "m2", 2),
    ] {
        claude(&mut session, &mut script, utc(at), id, OPUS, usd);
    }
    usage_report(
        [&session].into_iter(),
        &empty_ledger(&flat_prices()),
        &flat_prices(),
        holding("2026-03-28T00:00:00Z", true),
        UsagePeriod::Hours24,
        utc("2026-03-29T03:30:00Z"),
        &Seasonal::new("2026-03-28T22:00:00", 2, 3),
    )
}

fn stored_days() -> UsageReport {
    let million = usage(1_000_000, 0, 3_000_000, 0, 0);
    let row = |provider, model, reported| {
        let unreported = if reported > 0.0 {
            TokenUsage::default()
        } else {
            million
        };
        ledger_row(provider, model, million, unreported, reported, false)
    };
    stored_report(
        &flat_prices(),
        vec![
            row(Provider::Claude, OPUS, 0.0),
            row(Provider::Claude, SONNET, 0.0),
            row(Provider::OpenCode, OPUS, 2.5),
            row(Provider::OpenCode, QWEN, 0.25),
        ],
    )
}

#[test]
fn a_report_added_up_alone_is_itself() {
    let mut sessions = hourly_sessions();
    sessions.truncate(1);
    let reports = [
        hour_report(&sessions, holding("2026-12-01T00:00:00Z", true)),
        hour_report(&sessions, holding("2026-12-02T12:10:00Z", true)),
        hour_report(&[], holding("2026-12-01T00:00:00Z", true)),
        hours_across_spring(),
        stored_days(),
    ];
    assert!(reports[3].usd > 0.0 && reports[4].cache_savings_usd > 0.0);
    for report in reports {
        assert_eq!(added_up(&report, &[&report.parts()]), report);
    }
}

#[test]
fn an_hour_goes_to_the_bucket_that_holds_its_start() {
    let own = parts(
        UsagePeriod::Hours24,
        vec![
            point("2026-12-02T10:00:00Z", 0, Some(1.0)),
            point("2026-12-02T11:00:00Z", 0, Some(2.0)),
            point("2026-12-02T12:00:00Z", 0, Some(4.0)),
        ],
    );
    for (what, start, expected) in [
        ("the same hour", "2026-12-02T10:00:00Z", [9.0, 2.0, 4.0]),
        (
            "a zone of half hours",
            "2026-12-02T10:30:00Z",
            [9.0, 2.0, 4.0],
        ),
        ("a clock ahead", "2026-12-02T13:00:00Z", [1.0, 2.0, 12.0]),
        ("a clock behind", "2026-12-02T09:59:59Z", [9.0, 2.0, 4.0]),
    ] {
        let other = parts(UsagePeriod::Hours24, vec![point(start, 5, Some(8.0))]);
        let sum = added_up(&frame_of(&own), &[&own, &other]);
        assert_eq!(dollars(&sum), expected.map(Some), "{what}");
        let newest_first: Vec<f64> = sum.breakdown.iter().map(|share| share.usd).collect();
        assert_eq!(
            newest_first,
            [expected[2], expected[1], expected[0]],
            "{what}"
        );
        assert_eq!(sum.usd, expected.iter().sum::<f64>(), "{what}");
        assert_eq!(sum.points[2].start_local, own.points[2].start_local);
    }
}

#[test]
fn days_add_up_by_local_date_and_days_out_of_the_frame_go_to_its_ends() {
    let own = parts(
        UsagePeriod::Days7,
        vec![
            point("2026-12-01T00:00:00Z", 0, Some(1.0)),
            point("2026-12-02T00:00:00Z", 0, Some(2.0)),
        ],
    );
    let east = parts(
        UsagePeriod::Days7,
        vec![
            point("2026-11-29T16:00:00Z", 8, Some(4.0)),
            point("2026-11-30T16:00:00Z", 8, Some(8.0)),
            point("2026-12-01T16:00:00Z", 8, Some(16.0)),
            point("2026-12-02T16:00:00Z", 8, Some(32.0)),
        ],
    );
    let sum = added_up(&frame_of(&own), &[&own, &east]);
    assert_eq!(dollars(&sum), [Some(13.0), Some(50.0)]);
}

fn days_of_work(first_day: u32, period: UsagePeriod) -> UsageParts {
    let mut work = parts(period, Vec::new());
    for index in 0..4 {
        let usd = f64::from(first_day * 10 + index);
        let mut day = point("2026-12-01T00:00:00Z", 0, Some(usd));
        let later = TimeDelta::days(i64::from(first_day + index));
        day.start += later;
        day.start_local += later;
        work.points.push(day);
        work.models.push(model(Provider::Claude, "Opus", usd, 1));
    }
    work
}

#[test]
fn every_sum_agrees_wherever_the_days_of_another_machine_begin() {
    for period in [
        UsagePeriod::Hours24,
        UsagePeriod::Days7,
        UsagePeriod::Days30,
    ] {
        let own = days_of_work(6, period);
        for first_day in [1, 5, 6, 7, 12] {
            let other = days_of_work(first_day, period);
            let sum = added_up(&frame_of(&own), &[&own, &other]);
            let usd = f64::from((6 + first_day) * 40 + 12);
            let days: f64 = sum.breakdown.iter().map(|day| day.usd).sum();
            let chart: f64 = dollars(&sum).into_iter().flatten().sum();
            let all = [
                sum.usd,
                sum.models[0].usd,
                sum.providers[0].usd,
                sum.cost_by_type.input,
                days,
                chart,
            ];
            assert_eq!(all, [usd; 6], "{period:?} from day {first_day}");
            assert_eq!(sum.models[0].processed_tokens, 8);
            assert_eq!(sum.processed_tokens, 8);
        }
    }
}

#[test]
fn a_bucket_is_unknown_only_when_no_machine_knows_it() {
    let days = [
        "2026-11-30T00:00:00Z",
        "2026-12-01T00:00:00Z",
        "2026-12-02T00:00:00Z",
    ];
    let reading = UsageParts {
        complete: false,
        ..parts(
            UsagePeriod::Days7,
            vec![point(days[0], 0, None), point(days[1], 0, None)],
        )
    };
    let mut quiet = point(days[2], 0, None);
    quiet.providers = Some(Vec::new());
    let own = parts(
        UsagePeriod::Days7,
        vec![point(days[0], 0, None), point(days[1], 0, Some(1.0)), quiet],
    );

    let sum = added_up(&frame_of(&own), &[&own, &reading]);

    assert!(!sum.complete);
    assert_eq!(dollars(&sum), [None, Some(1.0), Some(0.0)]);
    assert_eq!(sum.breakdown.len(), 2);
    assert!(added_up(&frame_of(&own), &[&own, &own]).complete);
}

#[test]
fn machines_without_usage_add_up_to_zeros() {
    let idle = one_day(Vec::new(), Vec::new());
    let unused = one_day(
        vec![used(Provider::Codex, 0.0, 0)],
        vec![model(Provider::Codex, "GPT", 0.0, 0)],
    );
    let sum = added_up(&frame_of(&idle), &[&idle, &unused]);
    assert_eq!((sum.usd, sum.processed_tokens), (0.0, 0));
    assert!(sum.providers.is_empty() && sum.models.is_empty());
    assert_eq!(sum.points[0].providers, Some(Vec::new()));

    let free = one_day(
        vec![used(Provider::Grok, 0.0, 5)],
        vec![model(Provider::Grok, "Free", 0.0, 5)],
    );
    let sum = added_up(&frame_of(&idle), &[&idle, &free]);
    assert_eq!(sum.providers[0].share_percent, 0.0);
    assert_eq!(sum.models[0].share_percent, 0.0);
}

#[test]
fn agents_models_types_and_savings_of_machines_in_any_order_add_up() {
    use Provider::{Claude, Codex, OpenCode};
    let machines = [
        one_day(
            vec![used(Claude, 1.0, 10), used(Codex, 2.0, 20)],
            vec![model(Claude, "Opus", 1.0, 10), model(Codex, "GPT", 2.0, 20)],
        ),
        one_day(
            vec![used(OpenCode, 1.0, 3)],
            vec![model(OpenCode, "Opus", 1.0, 3)],
        ),
        UsageParts {
            cache_savings_usd: 0.5,
            ..one_day(
                vec![used(Claude, 4.0, 40)],
                vec![model(Claude, "Opus", 4.0, 40)],
            )
        },
    ];
    let frame = frame_of(&machines[0]);
    let [first, second, third] = machines.each_ref();
    let sum = added_up(&frame, &[first, second, third]);

    let agents: Vec<_> = sum
        .providers
        .iter()
        .map(|share| {
            (
                share.provider,
                share.usd,
                share.processed_tokens,
                share.share_percent,
            )
        })
        .collect();
    let expected = [
        (Claude, 5.0, 50, 62.5),
        (Codex, 2.0, 20, 25.0),
        (OpenCode, 1.0, 3, 12.5),
    ];
    assert_eq!(agents, expected);
    let models: Vec<_> = sum
        .models
        .iter()
        .map(|share| (share.provider, share.label.as_str(), share.usd, share.split))
        .collect();
    let expected = [
        (Claude, "Opus", 5.0, spent(5.0, 50)),
        (Codex, "GPT", 2.0, spent(2.0, 20)),
        (OpenCode, "Opus", 1.0, spent(1.0, 3)),
    ];
    assert_eq!(models, expected);
    assert_eq!((sum.tokens, sum.cost_by_type), {
        let all = spent(8.0, 73);
        (all.tokens, all.cost)
    });
    assert_eq!(sum.breakdown[0].split, spent(8.0, 73));
    assert_eq!(sum.cache_savings_usd, 0.5);
    for order in [[third, second, first], [second, first, third]] {
        assert_eq!(added_up(&frame, &order), sum);
    }
}

#[test]
fn sums_of_tokens_stop_at_the_largest_number() {
    let huge = one_day(
        vec![used(Provider::Claude, 1.0, u64::MAX)],
        vec![model(Provider::Claude, "Opus", 1.0, u64::MAX)],
    );
    let sum = added_up(&frame_of(&huge), &[&huge, &huge]);
    let all = [
        sum.processed_tokens,
        sum.tokens.output,
        sum.providers[0].processed_tokens,
        sum.models[0].processed_tokens,
        sum.breakdown[0].processed_tokens,
    ];
    assert_eq!(all, [u64::MAX; 5]);
}
