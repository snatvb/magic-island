use super::*;
use crate::installing;
use crate::note::tests::Folder;

const VERSION: Version = Version {
    major: 0,
    minor: 14,
    patch: 1,
};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

struct Plan {
    old_app_ends: Duration,
    can_start: bool,
    program_ends: Duration,
    proves_itself: Option<Duration>,
    copy_ends: Duration,
    failed_put_backs: u32,
}

const NEVER: Duration = Duration::MAX;
const GOOD: Plan = Plan {
    old_app_ends: seconds(1),
    can_start: true,
    program_ends: NEVER,
    proves_itself: Some(seconds(15)),
    copy_ends: Duration::ZERO,
    failed_put_backs: 0,
};

struct FakeHost {
    plan: Plan,
    note: UpdateNote,
    now: Duration,
    started: Duration,
    put_backs: u32,
    done: Vec<&'static str>,
}

impl FakeHost {
    fn since_start(&self) -> Duration {
        self.now - self.started
    }
}

impl UpdateHost for FakeHost {
    fn old_app_is_gone(&mut self) -> bool {
        self.now >= self.plan.old_app_ends
    }

    fn start_program(&mut self) -> Result<(), String> {
        self.started = self.now;
        self.done.push("start");
        if self.plan.can_start {
            Ok(())
        } else {
            Err("the file is gone".to_string())
        }
    }

    fn program_is_running(&mut self) -> bool {
        self.since_start() < self.plan.program_ends
    }

    fn another_copy_runs(&mut self) -> bool {
        self.since_start() < self.plan.copy_ends
    }

    fn put_old_program_back(&mut self) -> Result<(), String> {
        self.put_backs += 1;
        if self.put_backs <= self.plan.failed_put_backs {
            return Err("the file is busy".to_string());
        }
        self.done.push("put back");
        Ok(())
    }

    fn start_old_program(&mut self) -> Result<(), String> {
        let told = self.note.read().map(|told| told.step);
        assert!(matches!(told, Some(UpdateStep::Failed(_))), "{told:?}");
        self.done.push("start old");
        Ok(())
    }

    fn pause(&mut self, time: Duration) {
        self.now += time;
        let started = self.done.contains(&"start");
        let proves_itself = self.plan.proves_itself;
        if started && proves_itself.is_some_and(|after| self.since_start() >= after) {
            self.note.remove().unwrap();
        }
    }
}

fn finished(case: &str, plan: Plan, told: Option<UpdateProgress>) -> (FakeHost, Folder) {
    let folder = Folder::new(&format!("finish-{case}"));
    let note = folder.note();
    if let Some(told) = told {
        note.write(told).unwrap();
    }
    let mut host = FakeHost {
        plan,
        note: note.clone(),
        now: Duration::ZERO,
        started: Duration::ZERO,
        put_backs: 0,
        done: Vec::new(),
    };
    finish_update(&mut host, &note, VERSION, FinishTimings::default());
    (host, folder)
}

#[test]
fn each_end_of_an_update_leaves_this_program_and_this_note() {
    let failed = |failure| Some(UpdateStep::Failed(failure));
    let did_not_start = failed(UpdateFailure::DidNotStart);
    let back: &[&str] = &["start", "put back", "start old"];
    let cases = [
        ("proven", GOOD, &["start"][..], None, 16),
        (
            "quits-after-the-proof",
            Plan {
                program_ends: seconds(15),
                ..GOOD
            },
            &["start"],
            None,
            16,
        ),
        (
            "silent",
            Plan {
                proves_itself: None,
                ..GOOD
            },
            &["start"],
            Some(UpdateStep::Installing),
            31,
        ),
        (
            "old-app-stays",
            Plan {
                old_app_ends: NEVER,
                ..GOOD
            },
            &["put back"],
            failed(UpdateFailure::Replace),
            660,
        ),
        (
            "old-app-ends-after-the-way-back",
            Plan {
                old_app_ends: seconds(90),
                ..GOOD
            },
            &["put back", "start old"],
            failed(UpdateFailure::Replace),
            90,
        ),
        (
            "old-app-ends-late",
            Plan {
                old_app_ends: seconds(60),
                ..GOOD
            },
            &["start"],
            None,
            75,
        ),
        (
            "cannot-start",
            Plan {
                can_start: false,
                ..GOOD
            },
            back,
            did_not_start,
            1,
        ),
        (
            "ends-at-once",
            Plan {
                program_ends: Duration::ZERO,
                ..GOOD
            },
            back,
            did_not_start,
            1,
        ),
        (
            "ends-before-the-proof",
            Plan {
                program_ends: seconds(14),
                ..GOOD
            },
            back,
            did_not_start,
            15,
        ),
        (
            "ends-in-the-last-second",
            Plan {
                program_ends: seconds(30),
                proves_itself: None,
                ..GOOD
            },
            back,
            did_not_start,
            31,
        ),
        (
            "another-copy-proves",
            Plan {
                program_ends: Duration::ZERO,
                copy_ends: NEVER,
                ..GOOD
            },
            &["start"],
            None,
            16,
        ),
        (
            "another-copy-ends-too",
            Plan {
                program_ends: Duration::ZERO,
                copy_ends: seconds(2),
                ..GOOD
            },
            back,
            did_not_start,
            3,
        ),
        (
            "busy-files",
            Plan {
                program_ends: Duration::ZERO,
                failed_put_backs: 4,
                ..GOOD
            },
            back,
            did_not_start,
            2,
        ),
        (
            "files-stay-busy",
            Plan {
                program_ends: Duration::ZERO,
                failed_put_backs: u32::MAX,
                ..GOOD
            },
            &["start"],
            did_not_start,
            601,
        ),
    ];
    for (case, plan, done, step, whole_seconds) in cases {
        let (host, folder) = finished(case, plan, Some(installing(VERSION)));
        assert_eq!(host.done, done, "{case}");
        let told = folder.note().read().map(|told| told.step);
        assert_eq!(told, step, "{case}");
        assert_eq!(host.now.as_secs(), whole_seconds, "{case}");
    }
}

#[test]
fn without_a_note_the_new_program_is_started_and_not_watched() {
    let dies = Plan {
        program_ends: Duration::ZERO,
        ..GOOD
    };
    let (host, folder) = finished("no-note", dies, None);
    assert_eq!(host.done, ["start"]);
    assert_eq!(folder.note().read(), None);
}

#[test]
fn a_new_version_that_already_installs_the_next_one_is_left_alone() {
    let next = Version {
        patch: 2,
        ..VERSION
    };
    let dies = Plan {
        program_ends: Duration::ZERO,
        ..GOOD
    };
    let (host, folder) = finished("next", dies, Some(installing(next)));
    assert_eq!(host.done, ["start"]);
    assert_eq!(folder.note().read(), Some(installing(next)));
}

#[test]
fn the_supervisor_learns_the_process_the_version_and_the_program() {
    let program = Path::new("Мой остров/magic island.exe");
    let command = supervisor_command(Path::new("old.exe"), program, VERSION);
    let arguments: Vec<_> = command.get_args().map(|text| text.to_owned()).collect();
    let process = std::process::id().to_string();
    assert_eq!(arguments, ["--finish-update", &process, "0.14.1"]);
    let variables: Vec<_> = command.get_envs().collect();
    let variable = UPDATED_PROGRAM_VARIABLE.as_ref();
    assert_eq!(variables, [(variable, Some(program.as_os_str()))]);
}
