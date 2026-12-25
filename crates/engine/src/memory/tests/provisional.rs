use super::*;
use crate::backfill::{collect_backfill_days, land_backfill_days_from};
use crate::tests::claude_specs;
use magic_island_domain::period::day_bounds;
use magic_island_domain::period::memory_floor;
use magic_island_domain::session::Provider;
use magic_island_pricing::{ModelPrice, PriceOverride, PriceSettings};
use std::fs;
use std::path::Path;
use std::path::PathBuf;

const OLD_MODEL: &str = "claude-opus-5-5";

fn old_rows(input: u64) -> Vec<magic_island_ledger::LedgerRow> {
    let tokens = magic_island_pricing::TokenUsage {
        input,
        ..Default::default()
    };
    vec![magic_island_ledger::LedgerRow {
        provider: Provider::Claude,
        session: "old-session".to_string(),
        model: OLD_MODEL.to_string(),
        speed: magic_island_pricing::Speed::Standard,
        long_context: false,
        tokens,
        unreported: tokens,
        reported_usd: 0.0,
    }]
}

fn outdated_ledger_file(root: &TempRoot, now: DateTime<Utc>) -> PathBuf {
    outdated_ledger_file_with(
        root,
        preseeded_ledger(now, &[]),
        &[("2026-11-22", 2_000_000), ("2026-11-20", 1_000_000)],
    )
}

fn outdated_ledger_file_with(root: &TempRoot, mut old: Ledger, days: &[(&str, u64)]) -> PathBuf {
    for &(day, input) in days {
        let date = day_of(&format!("{day}T00:00:00Z"));
        let (start, end) = day_bounds(date, &Utc);
        old.insert(
            date,
            LedgerDay {
                rows: old_rows(input),
                ..LedgerDay::empty(start, end)
            },
        );
    }
    let text = old.to_json().replace(
        &format!("\"version\":{}", magic_island_ledger::LEDGER_VERSION),
        "\"version\":0",
    );
    let path = ledger_file(root, "outdated");
    fs::write(&path, text).expect("the old ledger file is written");
    path
}

const PROVISIONAL_NOW: &str = "2026-12-02T12:00:00Z";

fn provisional_source(name: &str) -> (TempRoot, PathBuf, DataSource<Utc>) {
    let root = TempRoot::new(name);
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let ledger_path = outdated_ledger_file(&root, utc(PROVISIONAL_NOW));
    let prices = PriceTable::embedded();
    assert!(
        magic_island_store::load_ledgers(&ledger_path, &prices, &[])
            .ledger
            .is_empty()
    );
    let source = started_source(&root, &ledger_path);
    (root, ledger_path, source)
}

fn started_source(root: &TempRoot, ledger_path: &Path) -> DataSource<Utc> {
    let now = utc(PROVISIONAL_NOW);
    let (_, clock) = movable_clock(now);
    let prices = PriceTable::embedded();
    let loaded = magic_island_store::load_ledgers(ledger_path, &prices, &[]);
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: Some(ledger_path.to_path_buf()),
        ledger: loaded.ledger,
        memory_since: memory_floor(now, &Utc),
    });
    if let Some(provisional) = loaded.provisional {
        source = source.with_provisional_ledger(provisional);
    }
    source.cold_scan().expect("the scan succeeds");
    source
}

fn point_usd(report: &UsageReport, day: &str) -> Option<f64> {
    let date = day_of(&format!("{day}T00:00:00Z"));
    report
        .points
        .iter()
        .find(|point| point.start_local.date() == date)
        .and_then(|point| point.providers.as_ref())
        .map(|providers| providers.iter().map(|usage| usage.usd).sum())
}

#[test]
fn an_outdated_ledger_shows_its_days_until_the_rebuild_lands() {
    let (_root, _ledger_path, mut source) = provisional_source("provisional-shown");
    let month = source.snapshot().month_usd;
    assert!(
        month.is_some_and(|usd| within(usd, 12.0)),
        "the old days count for the island month: {month:?}"
    );
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(report.points.iter().all(|point| point.providers.is_some()));
    assert!(within(report.usd, 12.0), "{}", report.usd);
    assert!(point_usd(&report, "2026-11-22").is_some_and(|usd| within(usd, 8.0)));
    assert!(!report.complete, "old days are only a guess");
    assert!(report.ledger.recounting);
    assert!(
        !source.usage_report(UsagePeriod::Days7).ledger.recounting,
        "the seven days come from memory, not from the outdated ledger"
    );
    let hours = source.usage_report(UsagePeriod::Hours24);
    assert!(!hours.ledger.recounting);
    assert!(hours.complete);

    source.run_ledger_backfill_sync();

    assert_eq!(source.provisional_days(), 0, "the fresh days replace them");
    let month = source.snapshot().month_usd;
    assert!(month.is_some_and(|usd| within(usd, 4.0)), "{month:?}");
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(report.complete);
    assert!(!report.ledger.recounting);
    assert!(within(report.usd, 4.0), "{}", report.usd);
    assert!(point_usd(&report, "2026-11-22").is_some_and(|usd| within(usd, 4.0)));
    assert!(point_usd(&report, "2026-11-20").is_some_and(|usd| within(usd, 0.0)));
}

#[test]
fn the_old_ledger_file_is_kept_until_the_rebuild_completes() {
    let (_root, ledger_path, mut source) = provisional_source("provisional-unsaved");
    let old_text = fs::read_to_string(&ledger_path).expect("the old ledger is on disk");
    source.capture_ledger_days();
    source.maintain_ledger();
    assert_eq!(
        fs::read_to_string(&ledger_path).expect("the ledger file stays"),
        old_text,
        "a partial rebuild never replaces the old days on disk"
    );
    assert!(source.provisional_days() > 0);

    source.run_ledger_backfill_sync();
    let written = fs::read_to_string(&ledger_path).expect("the backfill is saved");
    let saved = Ledger::from_json(&written).expect("the file parses");
    let far = saved
        .stored_day(day_of("2026-11-22T00:00:00Z"), &Utc)
        .expect("the fresh far day");
    let input: u64 = far.rows.iter().map(|row| row.tokens.input).sum();
    assert_eq!(input, 1_000_000, "the far day holds the fresh count");
}

#[test]
fn a_day_of_this_week_comes_from_memory_not_from_the_old_ledger() {
    let root = TempRoot::new("provisional-memory-day");
    root.write(
        "p/near.jsonl",
        &dated_session("2026-12-01", "msg_near"),
        Some(epoch("2026-12-01T10:01:00Z")),
    );
    let ledger_path = outdated_ledger_file_with(
        &root,
        Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
        &[("2026-12-01", 5_000_000), ("2026-11-20", 1_000_000)],
    );
    let source = started_source(&root, &ledger_path);
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(
        point_usd(&report, "2026-12-01").is_some_and(|usd| within(usd, 4.0)),
        "{:?}",
        point_usd(&report, "2026-12-01")
    );
    assert!(point_usd(&report, "2026-11-20").is_some_and(|usd| within(usd, 4.0)));
}

#[test]
fn old_days_outside_the_period_do_not_mark_it_recounting() {
    let root = TempRoot::new("provisional-far-only");
    let ledger_path = outdated_ledger_file_with(
        &root,
        Ledger::new(PriceTable::embedded().tiers(), Vec::new()),
        &[("2026-11-20", 1_000_000)],
    );
    let source = started_source(&root, &ledger_path);
    assert!(source.provisional_days() > 0);
    assert!(source.usage_report(UsagePeriod::Days30).ledger.recounting);
    assert!(!source.usage_report(UsagePeriod::Days7).ledger.recounting);
}

pub(super) fn opus_price(tier: Option<(u64, f64)>) -> BTreeMap<String, PriceOverride> {
    BTreeMap::from([(
        OLD_MODEL.to_string(),
        ModelPrice {
            input: 1.0,
            long_context: tier.map(|(above, input)| {
                Box::new(magic_island_pricing::Tier {
                    above_prompt_tokens: above,
                    price: ModelPrice {
                        input,
                        ..ModelPrice::default()
                    },
                })
            }),
            ..ModelPrice::default()
        }
        .into(),
    )])
}

#[test]
fn a_changed_user_tier_recounts_the_stored_days_without_a_restart() {
    let root = TempRoot::new("tier-change-recount");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc(PROVISIONAL_NOW);
    let (_, clock) = movable_clock(now);
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(opus_price(None).into());
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(prices.tiers(), Vec::new()),
        memory_since: memory_floor(now, &Utc),
    });
    source.set_price_settings(opus_price(None).into());
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(within(report.usd, 1.0), "{}", report.usd);
    assert!(report.complete);

    source.set_price_settings(opus_price(Some((100_000, 3.0))).into());
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(
        report.ledger.recounting,
        "the old days are a guess until recounted"
    );
    assert!(!report.complete);

    source.run_ledger_backfill_sync();
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(within(report.usd, 3.0), "{}", report.usd);
    assert!(!report.ledger.recounting);
    assert!(report.complete);
    let month = source.snapshot().month_usd;
    assert!(month.is_some_and(|usd| within(usd, 3.0)), "{month:?}");
}

fn group_price(tier: Option<(u64, f64)>) -> PriceSettings {
    PriceSettings {
        prices: BTreeMap::from([(
            "local".to_string(),
            ModelPrice {
                input: 1.0,
                long_context: tier.map(|(above, input)| {
                    Box::new(magic_island_pricing::Tier {
                        above_prompt_tokens: above,
                        price: ModelPrice {
                            input,
                            ..ModelPrice::default()
                        },
                    })
                }),
                ..ModelPrice::default()
            }
            .into(),
        )]),
        groups: BTreeMap::from([("local".to_string(), vec![OLD_MODEL.to_string()])]),
    }
}

#[test]
fn a_changed_group_threshold_recounts_the_stored_days() {
    let root = TempRoot::new("group-tier-recount");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc(PROVISIONAL_NOW);
    let (_, clock) = movable_clock(now);
    let mut prices = PriceTable::embedded();
    prices.set_price_settings(group_price(None));
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(prices.tiers(), Vec::new()),
        memory_since: memory_floor(now, &Utc),
    });
    source.set_price_settings(group_price(None));
    source.cold_scan().expect("the scan succeeds");
    source.run_ledger_backfill_sync();
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(within(report.usd, 1.0), "{}", report.usd);
    assert!(report.complete);

    source.set_price_settings(group_price(Some((100_000, 3.0))));
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(
        report.ledger.recounting,
        "the old days are a guess until recounted"
    );
    assert!(!report.complete);

    source.run_ledger_backfill_sync();
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(within(report.usd, 3.0), "{}", report.usd);
    assert!(!report.ledger.recounting);
    assert!(report.complete);
}

#[test]
fn a_backfill_counted_under_the_old_tier_is_dropped_and_retried() {
    let root = TempRoot::new("tier-change-in-flight");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    let now = utc(PROVISIONAL_NOW);
    let (_, clock) = movable_clock(now);
    let mut old_prices = PriceTable::embedded();
    old_prices.set_price_settings(opus_price(None).into());
    let mut source = root.source(clock).with_ledger(LedgerConfig {
        path: None,
        ledger: Ledger::new(old_prices.tiers(), Vec::new()),
        memory_since: memory_floor(now, &Utc),
    });
    source.set_price_settings(opus_price(None).into());
    source.cold_scan().expect("the scan succeeds");
    let dates = source.sync_plan(now).expect("a ledger plan").backfill_dates;
    let generation = source.backfill_generation;
    let in_flight = collect_backfill_days(&claude_specs(&root.path), &old_prices, &Utc, &dates);
    source.backfill_running = true;

    source.set_price_settings(opus_price(Some((100_000, 3.0))).into());
    assert!(!land_backfill_days_from(&mut source, generation, in_flight));
    assert!(source.backfill_retry.is_none(), "the recount starts again");

    source.run_ledger_backfill_sync();
    let report = source.usage_report(UsagePeriod::Days30);
    assert!(within(report.usd, 3.0), "{}", report.usd);
}

#[test]
fn a_restart_before_the_rebuild_completes_still_shows_the_old_days() {
    let (root, ledger_path, mut source) = provisional_source("provisional-restart");
    source.capture_ledger_days();
    source.maintain_ledger();
    drop(source);

    let restarted = started_source(&root, &ledger_path);
    assert!(restarted.provisional_days() > 0);
    let report = restarted.usage_report(UsagePeriod::Days30);
    assert!(within(report.usd, 12.0), "{}", report.usd);
    assert!(report.ledger.recounting);
    let month = restarted.snapshot().month_usd;
    assert!(month.is_some_and(|usd| within(usd, 12.0)), "{month:?}");
}

#[cfg(unix)]
fn retiered_ledger_file(root: &TempRoot) -> PathBuf {
    let mut stored = Ledger::new(BTreeMap::from([(OLD_MODEL.to_string(), 1)]), Vec::new());
    let mut date = day_of("2026-11-02T00:00:00Z");
    while date <= day_of("2026-12-01T00:00:00Z") {
        let (start, end) = day_bounds(date, &Utc);
        stored.insert(
            date,
            LedgerDay {
                rows: old_rows(1_000_000),
                ..LedgerDay::empty(start, end)
            },
        );
        date = date.succ_opt().expect("a next day");
    }
    let path = ledger_file(root, "retiered");
    fs::write(&path, stored.to_json()).expect("the old ledger file is written");
    path
}

#[cfg(unix)]
fn saved_with_current_tiers(path: &Path) -> bool {
    let tiers = PriceTable::embedded().tiers();
    fs::read_to_string(path)
        .ok()
        .and_then(|text| Ledger::from_json(&text).ok())
        .is_some_and(|ledger| ledger.fits(&tiers, &[]))
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the mode is set");
}

#[cfg(unix)]
#[test]
fn a_recount_settled_by_maintenance_reaches_the_open_usage_window() {
    let root = TempRoot::new("provisional-settled-by-maintenance");
    root.write(
        "p/far.jsonl",
        &dated_session("2026-11-22", "msg_far"),
        Some(epoch("2026-11-22T10:01:00Z")),
    );
    root.write(
        "p/near.jsonl",
        &dated_session("2026-12-01", "msg_near"),
        Some(epoch("2026-12-01T10:01:00Z")),
    );
    let ledger_path = retiered_ledger_file(&root);
    let mut source = started_source(&root, &ledger_path);
    assert_eq!(source.provisional_days(), 29);
    source.run_ledger_backfill_sync();
    let near = root.path.join("p/near.jsonl");
    set_mode(&near, 0o000);
    source.read_changed(Provider::Claude, vec![near.clone()]);
    assert!(source.usage_report(UsagePeriod::Days30).ledger.recounting);

    let (events, receiver) = std::sync::mpsc::channel();
    let (reports, reports_rx) = std::sync::mpsc::channel();
    let time = crate::loop_time::ManualTime::new();
    let loop_time = time.clone();
    let timings = LoopTimings {
        between_snapshots: Duration::ZERO,
        idle_rebuild: std::time::Duration::from_millis(100),
        ..LoopTimings::default()
    };
    let handle = std::thread::spawn(move || {
        run_loop(
            source,
            receiver,
            loop_time,
            timings,
            crate::tests::support::outputs(
                |_| {},
                |_| {},
                move |report| {
                    let _ = reports.send(report);
                },
                |_| {},
            ),
        );
    });
    events
        .send(DataEvent::UsageRequested(UsagePeriod::Days30))
        .unwrap();
    time.run_for(timings.batch);
    let first = reports_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the first report arrives");
    assert!(
        first.ledger.recounting,
        "this week's days are still old guesses"
    );

    set_mode(&near, 0o644);
    time.keep_pace_until(timings.idle_rebuild, || {
        saved_with_current_tiers(&ledger_path)
    });
    let settled = reports_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("the settled recount reaches the open window");
    assert!(!settled.ledger.recounting);
    drop(events);
    handle.join().expect("the loop thread ends");
}
