#![cfg(windows)]

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio, exit};
use std::sync::Once;
use std::thread::sleep;
use std::time::{Duration, Instant};

use magic_island_update::{
    FinishTimings, ProgramSwap, UpdateFailure, UpdateNote, UpdateProgress, UpdateStep, Version,
    finish_update, installing,
};
use magic_island_win::UpdateHandover;

const PROGRAM: &str = "Magic Island.exe";
const FOLDER_VARIABLE: &str = "MAGIC_ISLAND_TEST_FOLDER";
const OLD_APP_VARIABLE: &str = "MAGIC_ISLAND_TEST_OLD_APP";
const GIVE_UP_AFTER: Duration = Duration::from_secs(30);
const VERSION: Version = Version {
    major: 0,
    minor: 14,
    patch: 1,
};

fn swap_in(folder: &Path) -> ProgramSwap {
    ProgramSwap::for_running(&folder.join(PROGRAM))
}

fn note_in(folder: &Path) -> UpdateNote {
    UpdateNote::in_file(Some(folder.join("data").join("update.json")))
}

fn log(folder: &Path, line: &str) {
    let mut options = OpenOptions::new();
    let file = options.create(true).append(true);
    let mut file = file.open(folder.join("log.txt")).unwrap();
    file.write_all(format!("{line}\n").as_bytes()).unwrap();
}

fn play_role_of_a_program() {
    static ONE_THREAD: Once = Once::new();
    ONE_THREAD.call_once(|| {
        if let Some(folder) = std::env::var_os(FOLDER_VARIABLE) {
            play_role(Path::new(&folder));
            exit(0);
        }
    });
}

fn play_role(folder: &Path) {
    let swap = swap_in(folder);
    let behaves = |name: &str| fs::read_to_string(folder.join(name)).unwrap();
    if std::env::current_exe().unwrap() == swap.aside {
        supervise(folder, &swap);
        log(folder, "supervisor ended");
    } else if swap.staged.exists() {
        log(folder, "old app");
        hand_over(folder, &swap);
        if behaves("old") == "stays" {
            outlive_the_supervisor(folder);
        }
    } else if swap.aside.exists() {
        log(folder, "new program");
        match behaves("new").as_str() {
            "proves" => note_in(folder).prove(VERSION).unwrap(),
            "is quiet" => outlive_the_supervisor(folder),
            _ => {}
        }
    } else {
        log(folder, "old program is back");
    }
}

fn outlive_the_supervisor(folder: &Path) {
    let began = Instant::now();
    let log = || fs::read_to_string(folder.join("log.txt")).unwrap_or_default();
    while !log().contains("supervisor ended") && began.elapsed() < GIVE_UP_AFTER {
        sleep(Duration::from_millis(50));
    }
}

fn hand_over(folder: &Path, swap: &ProgramSwap) {
    let start_supervisor = || {
        Command::new(&swap.aside)
            .env(OLD_APP_VARIABLE, std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map(drop)
    };
    if let Err(error) = swap.hand_over(&start_supervisor) {
        log(folder, &error.reason);
    } else if fs::read_to_string(folder.join("new")).unwrap() == "vanishes" {
        fs::remove_file(&swap.running).unwrap();
    }
}

fn supervise(folder: &Path, swap: &ProgramSwap) {
    let old_app = std::env::var(OLD_APP_VARIABLE).unwrap().parse().unwrap();
    let instance = format!("Local\\magic-island-test-{}", std::process::id());
    let mut handover = UpdateHandover::new(old_app, swap.running.clone(), instance).unwrap();
    let timings = FinishTimings {
        quit_within: Duration::from_millis(1500),
        watch_for: Duration::from_millis(2500),
        go_back_within: Duration::from_millis(1500),
        look_every: Duration::from_millis(50),
    };
    finish_update(&mut handover, &note_in(folder), VERSION, timings);
}

struct Update {
    folder: PathBuf,
}

impl Update {
    fn run(case: &str, old: &str, new: &str) -> Update {
        let name = format!("finish Остров {case} {}", std::process::id());
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let this_test = std::env::current_exe().unwrap();
        let swap = swap_in(&folder);
        for (program, behaviour, file) in [(&swap.running, old, "old"), (&swap.staged, new, "new")]
        {
            fs::hard_link(&this_test, program).unwrap();
            fs::write(folder.join(file), behaviour).unwrap();
        }
        note_in(&folder).write(installing(VERSION)).unwrap();
        let old_app = Command::new(&swap.running)
            .env(FOLDER_VARIABLE, &folder)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        assert!(old_app.unwrap().success());
        Update { folder }
    }

    fn wait_for_log(&self, expected: &[&str]) {
        let began = Instant::now();
        let mut seen = Vec::new();
        while began.elapsed() < GIVE_UP_AFTER {
            let text = fs::read_to_string(self.folder.join("log.txt")).unwrap_or_default();
            seen = text.lines().map(str::to_string).collect();
            seen.sort();
            if seen == expected {
                return;
            }
            sleep(Duration::from_millis(50));
        }
        panic!("the log says {seen:?} and not {expected:?}");
    }

    fn assert_leaves(&self, new_is_in_place: bool, step: Option<UpdateStep>) {
        let told = step.map(|step| UpdateProgress {
            version: VERSION,
            step,
        });
        assert_eq!(note_in(&self.folder).read(), told);
        let swap = swap_in(&self.folder);
        assert!(swap.running.exists());
        assert!(!swap.staged.exists());
        assert_eq!(swap.aside.exists(), new_is_in_place);
    }
}

impl Drop for Update {
    fn drop(&mut self) {
        let began = Instant::now();
        while fs::remove_dir_all(&self.folder).is_err() && began.elapsed() < GIVE_UP_AFTER {
            sleep(Duration::from_millis(100));
        }
    }
}

#[test]
fn a_new_program_that_proves_itself_stays() {
    play_role_of_a_program();
    let update = Update::run("proves", "quits", "proves");
    update.wait_for_log(&["new program", "old app", "supervisor ended"]);
    update.assert_leaves(true, None);
}

#[test]
fn a_new_program_that_dies_at_once_is_replaced_by_the_old_one() {
    play_role_of_a_program();
    let update = Update::run("dies", "quits", "dies");
    let expected = [
        "new program",
        "old app",
        "old program is back",
        "supervisor ended",
    ];
    update.wait_for_log(&expected);
    let failed = UpdateStep::Failed(UpdateFailure::DidNotStart);
    update.assert_leaves(false, Some(failed));
}

#[test]
fn a_new_program_that_vanishes_before_the_start_is_replaced_by_the_old_one() {
    play_role_of_a_program();
    let update = Update::run("vanishes", "quits", "vanishes");
    update.wait_for_log(&["old app", "old program is back", "supervisor ended"]);
    let failed = UpdateStep::Failed(UpdateFailure::DidNotStart);
    update.assert_leaves(false, Some(failed));
}

#[test]
fn a_new_program_that_runs_without_a_proof_is_left_alone() {
    play_role_of_a_program();
    let update = Update::run("quiet", "quits", "is quiet");
    update.wait_for_log(&["new program", "old app", "supervisor ended"]);
    update.assert_leaves(true, Some(UpdateStep::Installing));
}

#[test]
fn an_old_app_that_does_not_quit_keeps_its_place_and_nothing_is_started() {
    play_role_of_a_program();
    let update = Update::run("stays", "stays", "proves");
    update.wait_for_log(&["old app", "supervisor ended"]);
    let failed = UpdateStep::Failed(UpdateFailure::Replace);
    update.assert_leaves(false, Some(failed));
}
