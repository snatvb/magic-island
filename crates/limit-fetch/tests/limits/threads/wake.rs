use super::*;

enum Setup {
    Queued(usize),
    Absent,
    Gone,
    SentLater(Duration),
}

enum Elapsed {
    Under(Duration),
    AtLeast(Duration),
}

impl Elapsed {
    fn holds_for(&self, elapsed: Duration) -> bool {
        match self {
            Elapsed::Under(bound) => elapsed < *bound,
            Elapsed::AtLeast(bound) => elapsed >= *bound,
        }
    }
}

struct WakeCase {
    name: &'static str,
    setup: Setup,
    interval: Duration,
    trigger: FetchTrigger,
    elapsed: Elapsed,
}

fn wake_cases() -> Vec<WakeCase> {
    vec![
        WakeCase {
            name: "one queued wake",
            setup: Setup::Queued(1),
            interval: Duration::from_secs(2),
            trigger: FetchTrigger::Explicit,
            elapsed: Elapsed::Under(Duration::from_millis(200)),
        },
        WakeCase {
            name: "five queued wakes",
            setup: Setup::Queued(5),
            interval: Duration::from_secs(2),
            trigger: FetchTrigger::Explicit,
            elapsed: Elapsed::Under(Duration::from_millis(200)),
        },
        WakeCase {
            name: "three queued wakes",
            setup: Setup::Queued(3),
            interval: Duration::from_secs(2),
            trigger: FetchTrigger::Explicit,
            elapsed: Elapsed::Under(Duration::from_millis(200)),
        },
        WakeCase {
            name: "absent wake",
            setup: Setup::Absent,
            interval: Duration::from_millis(300),
            trigger: FetchTrigger::Background,
            elapsed: Elapsed::AtLeast(Duration::from_millis(300)),
        },
        WakeCase {
            name: "absent wake, short interval",
            setup: Setup::Absent,
            interval: Duration::from_millis(50),
            trigger: FetchTrigger::Background,
            elapsed: Elapsed::AtLeast(Duration::from_millis(50)),
        },
        WakeCase {
            name: "gone sender",
            setup: Setup::Gone,
            interval: Duration::from_millis(300),
            trigger: FetchTrigger::Background,
            elapsed: Elapsed::AtLeast(Duration::from_millis(300)),
        },
        WakeCase {
            name: "gone sender, short interval",
            setup: Setup::Gone,
            interval: Duration::from_millis(50),
            trigger: FetchTrigger::Background,
            elapsed: Elapsed::AtLeast(Duration::from_millis(50)),
        },
        WakeCase {
            name: "wake sent from another thread",
            setup: Setup::SentLater(Duration::from_millis(100)),
            interval: Duration::from_secs(5),
            trigger: FetchTrigger::Explicit,
            elapsed: Elapsed::Under(Duration::from_secs(1)),
        },
    ]
}

fn arrange(setup: Setup) -> (Option<mpsc::Sender<()>>, mpsc::Receiver<()>) {
    let (sender, wake) = mpsc::channel();
    match setup {
        Setup::Queued(count) => {
            for _ in 0..count {
                sender.send(()).expect("the receiver is alive");
            }
            (Some(sender), wake)
        }
        Setup::Absent => (Some(sender), wake),
        Setup::Gone => (None, wake),
        Setup::SentLater(delay) => {
            thread::spawn(move || {
                thread::sleep(delay);
                let _ = sender.send(());
            });
            (None, wake)
        }
    }
}

#[test]
fn a_wait_ends_with_its_trigger_and_an_empty_queue() {
    for case in wake_cases() {
        let (_sender, wake) = arrange(case.setup);

        let started = Instant::now();
        let trigger = wait_for_wake(&wake, case.interval);
        let elapsed = started.elapsed();

        assert_eq!(trigger, case.trigger, "{}", case.name);
        assert!(
            case.elapsed.holds_for(elapsed),
            "{}: {elapsed:?}",
            case.name
        );
        assert!(
            !matches!(wake.try_recv(), Ok(())),
            "{}: a wake is still queued",
            case.name
        );
    }
}
