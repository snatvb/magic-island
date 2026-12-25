use super::*;
use magic_island_domain::compare::CompareQuery;
use magic_island_domain::period::UsagePeriod;
use magic_island_pricing::PriceSettings;

const USD_PER_ANSWER: f64 = 4.0;
const TICK: u64 = 50;

#[derive(Clone)]
enum Step {
    LogAnswer,
    Send(DataEvent),
    Disconnect,
}

fn answers_shown(steps: &[(u64, Step)], until: u64) -> Vec<(u64, usize)> {
    let root = TempRoot::new("snapshot-spacing");
    root.write("p/s1.jsonl", &prompt("2026-11-25T10:00:00.000Z"), None);
    let file = root.path.join("p/s1.jsonl");
    let (_, clock) = movable_clock(utc("2026-11-25T10:05:00Z"));
    let mut source = root.source(clock);
    source.cold_scan().expect("scan succeeds");
    let (events, snapshots, handle, time) = spawn_loop(source, LoopTimings::default());
    next_snapshot(&snapshots, Duration::from_secs(2));
    let answers = |now: IslandSnapshot| (now.today_usd / USD_PER_ANSWER).round() as usize;
    let mut shown = Vec::new();
    for at in (0..=until).step_by(TICK as usize) {
        shown.extend(snapshots.try_iter().map(|now| (at, answers(now))));
        for (index, (_, step)) in steps.iter().enumerate().filter(|(_, step)| step.0 == at) {
            match step {
                Step::LogAnswer => {
                    let id = format!("msg_{index}");
                    append_line(
                        &file,
                        &opus_line("2026-11-25T10:01:00.000Z", &id, "end_turn"),
                    );
                    events.send(changed(vec![file.clone()])).unwrap();
                }
                Step::Send(event) => events.send(event.clone()).unwrap(),
                Step::Disconnect => {
                    drop(events);
                    handle.join().expect("the loop thread ends");
                    shown.extend(snapshots.try_iter().map(|now| (at, answers(now))));
                    return shown;
                }
            }
        }
        time.run_for(Duration::from_millis(TICK));
    }
    shown
}

#[test]
fn a_stream_of_changes_is_shown_after_its_first_batch_and_then_once_a_second() {
    let stream: Vec<(u64, Step)> = (0..50)
        .map(|change| (1_000 + change * 100, Step::LogAnswer))
        .collect();
    assert_eq!(
        answers_shown(&stream, 6_000),
        [
            (1_250, 3),
            (2_250, 13),
            (3_250, 23),
            (4_250, 33),
            (5_250, 43)
        ]
    );
}

#[test]
fn a_request_is_answered_in_its_batch_with_the_changes_around_it() {
    let query = CompareQuery {
        period: UsagePeriod::Days7,
        model: None,
        against: Vec::new(),
    };
    let no_limits = DataEvent::Limits {
        provider: Provider::Claude,
        windows: Vec::new(),
        problem: None,
    };
    for request in [
        DataEvent::UsageRequested(UsagePeriod::Days7),
        DataEvent::CompareRequested(query),
        DataEvent::Prices(PriceSettings::default()),
        DataEvent::Refresh,
        DataEvent::ViewChanged,
        DataEvent::PeersWanted(true),
        no_limits,
    ] {
        let sent = Step::Send(request.clone());
        let between = [
            (0, Step::LogAnswer),
            (100, sent.clone()),
            (150, Step::LogAnswer),
        ];
        assert_eq!(answers_shown(&between, 1_500), [(350, 2)], "{request:?}");
        let first = [(0, sent.clone()), (100, Step::LogAnswer)];
        assert_eq!(answers_shown(&first, 1_500), [(250, 1)], "{request:?}");
        let late = [(0, Step::LogAnswer), (900, sent)];
        assert_eq!(answers_shown(&late, 1_500), [(1_000, 1)], "{request:?}");
    }
}

#[test]
fn a_disconnect_ends_the_wait_of_a_change_at_once() {
    let steps = [(0, Step::LogAnswer), (300, Step::Disconnect)];
    assert_eq!(answers_shown(&steps, 1_500), [(300, 1)]);
}
