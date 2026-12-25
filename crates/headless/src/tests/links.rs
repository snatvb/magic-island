use magic_island_domain::session::Provider;
use magic_island_settings::SharedNews;
use magic_island_sync::UsagePeriod;

use super::*;

use crate::{Running, run_on, start};

const ACCEPT: &str = "accept = [\"caller\"]";
const CONNECT: &str = "connect = [\"dialled\"]";

fn sync(machines: &str) -> String {
    format!("[sync]\nname = \"mini\"\nport = {PORT}\n{machines}\n")
}

fn started(options: &Options, network: &Arc<LocalNetwork>) -> Running {
    start(
        options,
        None,
        Arc::clone(network) as Arc<dyn Network>,
        TIMINGS,
    )
    .unwrap()
}

#[test]
fn every_listed_machine_gets_the_state_counted_with_its_own_view() {
    let cases = [
        (ACCEPT.to_string(), true, false),
        (CONNECT.to_string(), false, true),
        (format!("{ACCEPT}\n{CONNECT}"), true, true),
    ];
    for (machines, accepts, connects) in cases {
        let folder = Folder::with_two_sessions();
        let network = LocalNetwork::new();
        let options = folder.options(&sync(&machines), &["--no-limits"]);
        let running = started(&options, &network);
        let caller = accepts.then(|| Machine::greet(network.stream_to_the_island(), "caller"));
        let dialled = connects.then(|| Machine::greet(network.stream_from_the_island(), "dialled"));
        let caller = caller.map(|machine| machine.views(Period::Today));
        let dialled = dialled.map(|machine| machine.views(Period::Days7));
        if let Some(caller) = caller {
            assert_eq!(caller.icon_of_the_island, MachineIcon::Server);
            let state = caller.state();
            assert_eq!(state.period, Period::Today, "{machines}");
            assert_eq!(titles(&state), [TODAY_TITLE], "{machines}");
        }
        if let Some(dialled) = dialled {
            let state = dialled.state();
            assert_eq!(state.period, Period::Days7, "{machines}");
            assert_eq!(titles(&state), [TODAY_TITLE, EARLIER_TITLE], "{machines}");
        }
        running.server.hub.stop();
    }
}

#[test]
fn a_machine_gets_limits_and_usage_and_its_news_change_nothing() {
    log_text();
    let folder = Folder::with_two_sessions();
    let limits_file = folder.path.join("limits.json");
    let answer = include_str!("../../../agent-claude/tests/fixtures/get_usage.json");
    fs::write(&limits_file, answer).unwrap();
    let network = LocalNetwork::new();
    let flags = ["--fake-limits", limits_file.to_str().unwrap()];
    let running = started(&folder.options(&sync(ACCEPT), &flags), &network);
    let machine = Machine::greet(network.stream_to_the_island(), "quiet-mac");
    machine.outbox.shared(&SharedNews::default());
    machine.outbox.limits(&[]);
    machine.outbox.state(foreign_state());
    let machine = machine.views(Period::Today);

    let limits = machine.wait_for(|message| match message {
        Received::Limits(limits) => Some(limits),
        Received::State(_) => None,
        _ => panic!("only limits and states come unasked"),
    });
    let providers: Vec<Provider> = limits.iter().map(|limits| limits.provider).collect();
    assert_eq!(providers, [Provider::Claude]);

    machine.outbox.usage(&foreign_usage());
    machine.outbox.ask_usage(UsagePeriod::Days7);
    let usage = machine.wait_for(|message| match message {
        Received::Usage(usage) => Some(usage),
        Received::Limits(_) | Received::State(_) => None,
        _ => panic!("the island asks for nothing and shows no view of its own"),
    });
    let tokens: u64 = usage
        .models
        .iter()
        .map(|model| model.split.tokens.input)
        .sum();
    assert_eq!((usage.period, tokens), (UsagePeriod::Days7, 2_000_000));

    machine.outbox.close();
    let left = || {
        log_text()
            .contains("disconnected from quiet-mac")
            .then_some(())
    };
    wait_for("the end of the link", left);
    let log = log_text();
    assert_eq!(
        log.matches("quiet-mac").count(),
        2,
        "linked and left: {log}"
    );
    assert!(!log.contains("Secret"), "{log}");
    assert!(!log.contains("session-02"), "{log}");
    running.server.hub.stop();
}

#[test]
fn machines_link_once_tailscale_starts_after_the_server() {
    let folder = Folder::with_two_sessions();
    let network = LocalNetwork::new();
    network.tailscale_runs.store(false, SeqCst);
    let machines = format!("{ACCEPT}\n{CONNECT}");
    let running = started(
        &folder.options(&sync(&machines), &["--no-limits"]),
        &network,
    );
    wait_for("several questions", || {
        (network.questions.load(SeqCst) > 4).then_some(())
    });
    network.tailscale_runs.store(true, SeqCst);
    for (stream, name) in [
        (network.stream_to_the_island(), "caller"),
        (network.stream_from_the_island(), "dialled"),
    ] {
        let machine = Machine::greet(stream, name).views(Period::Today);
        assert_eq!(titles(&machine.state()), [TODAY_TITLE], "{name}");
    }
    running.server.hub.stop();
}

#[test]
fn without_exit_after_it_runs_and_keeps_its_settings_file_until_it_is_stopped() {
    let folder = Folder::with_two_sessions();
    let network = LocalNetwork::new();
    let options = folder.options(&sync(ACCEPT), &["--no-limits"]);
    let own_network = Arc::clone(&network);
    let run = thread::spawn(move || run_on(&options, None, own_network, TIMINGS));
    let machine = Machine::greet(network.stream_to_the_island(), "caller").views(Period::Today);
    assert_eq!(titles(&machine.state()), [TODAY_TITLE]);
    assert!(!run.is_finished());
    let name = magic_island_store::instance_name(Some(&folder.settings_file()));
    let second = magic_island_platform::instance::claim_instance(&name).unwrap();
    assert!(second.is_none(), "another one could start beside it");
}
