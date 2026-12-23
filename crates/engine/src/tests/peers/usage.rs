use super::*;

use std::collections::BTreeMap;

use magic_island_domain::period::UsagePeriod::{self, Days7, Days30, Hours24};
use magic_island_island::usage::UsageParts;
use magic_island_pricing::ModelPrice;

const LEFT: Option<&ViewSettings> = None;

fn answers(heard: &[Heard]) -> Vec<(&str, UsagePeriod)> {
    heard
        .iter()
        .filter_map(|one| match one {
            Heard::Usage(peer, usage) => Some((peer.as_str(), usage.period)),
            _ => None,
        })
        .collect()
}

fn started(name: &str) -> Served {
    Served::started(finished_logs(name), &on_period(Period::Today))
}

fn own_prices_without_codex() -> ViewSettings {
    let mut view = on_period(Period::Today);
    view.agents.toggle_sessions(Provider::Codex.key());
    let opus = "claude-opus-5-5".to_string();
    let price = ModelPrice {
        input: 1_000.0,
        ..ModelPrice::default()
    };
    view.prices = PriceSettings {
        groups: BTreeMap::from([("Mine".to_string(), vec![opus.clone()])]),
        ..BTreeMap::from([(opus, price.into())]).into()
    };
    view
}

fn counted_with(served: &Served, view: &ViewSettings, period: UsagePeriod) -> UsageParts {
    let (_, clock) = movable_clock(utc(NOON));
    let mut source = scanned_source(&served.root, view.switches(), clock);
    source.set_price_settings(view.prices.clone());
    source.usage_report(period).parts()
}

#[test]
fn a_wish_is_answered_once_the_way_the_peer_counts() {
    let served = started("usage-view");
    served.batch([served.append_codex_answer()]);
    let view = own_prices_without_codex();
    served.batch([joins("mac", &view)]);

    let heard = served.batch([asks_usage("mac", Days7)]);

    let expected = counted_with(&served, &view, Days7);
    let own = counted_with(&served, &on_period(Period::Today), Days7);
    assert_eq!(own.models.len(), 2, "{own:?}");
    assert_eq!(expected.models.len(), 1, "{expected:?}");
    assert_eq!(expected.models[0].label, "Mine");
    assert!(
        matches!(&heard[..], [Heard::Usage(peer, usage)] if peer == "mac" && *usage == expected),
        "{heard:?}"
    );
    let later = served.batch([served.append_claude_answer("msg_new")]);
    assert_eq!(trace(&later), ["own", "mac"]);
    assert_eq!(answers(&later), []);
    served.stop();
}

#[test]
fn the_last_wish_of_every_peer_in_a_batch_is_answered() {
    let served = started("usage-last");
    let view = on_period(Period::Today);
    let heard = served.batch([
        asks_usage("mac", Days7),
        joins("mac", &view),
        joins("nas", &view),
        asks_usage("nas", Hours24),
        asks_usage("mac", Days30),
    ]);
    assert_eq!(answers(&heard), [("mac", Days30), ("nas", Hours24)]);
    served.stop();
}

#[test]
fn a_wish_of_a_peer_without_a_view_or_that_left_is_ignored() {
    let view = on_period(Period::Today);
    let served = started("usage-ignored");
    for (what, events) in [
        ("no view", vec![asks_usage("mac", Days7)]),
        ("a view later", vec![joins("mac", &view)]),
        (
            "left after it asked",
            vec![asks_usage("mac", Days7), peer_view("mac", LEFT)],
        ),
        ("asks after it left", vec![asks_usage("mac", Days7)]),
        (
            "back on a new link",
            vec![
                joins("mac", &view),
                asks_usage("mac", Days7),
                peer_view("mac", LEFT),
                joins("mac", &view),
            ],
        ),
        (
            "sync restarts",
            vec![
                asks_usage("mac", Days7),
                DataEvent::PeersWanted(true),
                joins("mac", &view),
            ],
        ),
        (
            "sync is off",
            vec![
                DataEvent::PeersWanted(false),
                joins("mac", &view),
                asks_usage("mac", Days7),
            ],
        ),
    ] {
        let heard = served.batch(events);
        assert_eq!(answers(&heard), [], "{what}");
    }
    served.stop();
}

#[test]
fn a_wish_of_a_peer_leaves_the_own_usage_page_alone() {
    let served = started("usage-own");
    let own_reports = |heard: &[Heard]| {
        let own = heard.iter().filter(|one| matches!(one, Heard::OwnUsage));
        own.count()
    };
    let asked = served.batch([
        joins("mac", &on_period(Period::Today)),
        asks_usage("mac", Days7),
    ]);
    assert_eq!((answers(&asked).len(), own_reports(&asked)), (1, 0));
    let both = served.batch([asks_usage("mac", Days30), DataEvent::UsageRequested(Days7)]);
    assert_eq!(
        (answers(&both), own_reports(&both)),
        (vec![("mac", Days30)], 1)
    );
    served.stop();
}
