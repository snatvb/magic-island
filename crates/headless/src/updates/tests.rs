use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use magic_island_update::installing;

use super::*;

const SECOND: Duration = Duration::from_secs(1);

pub(crate) fn newer() -> Version {
    Version {
        major: own_version().major + 1,
        ..own_version()
    }
}

pub(crate) fn downloading(version: Version) -> UpdateProgress {
    UpdateProgress {
        version,
        step: UpdateStep::Downloading,
    }
}

pub(crate) fn failed(version: Version, why: UpdateFailure) -> UpdateProgress {
    UpdateProgress {
        version,
        step: UpdateStep::Failed(why),
    }
}

#[derive(Default)]
pub(crate) struct FakeUnit {
    pub lives: Cell<bool>,
    pub refuses: Cell<bool>,
    pub started: RefCell<Vec<Version>>,
}

impl Updater for Rc<FakeUnit> {
    fn is_updating(&self) -> bool {
        self.lives.get()
    }

    fn start(&self, version: Version) -> Result<(), String> {
        if self.refuses.get() {
            return Err("no bus".to_string());
        }
        self.started.borrow_mut().push(version);
        self.lives.set(true);
        Ok(())
    }
}

pub(crate) struct Lab {
    folder: PathBuf,
    pub note: UpdateNote,
    pub unit: Rc<FakeUnit>,
}

impl Lab {
    pub fn new() -> Lab {
        static CREATED: AtomicUsize = AtomicUsize::new(0);
        let serial = CREATED.fetch_add(1, SeqCst);
        let name = format!("magic-island-own-updates-{}-{serial}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Lab {
            note: UpdateNote::in_file(Some(folder.join("update.json"))),
            folder,
            unit: Rc::default(),
        }
    }

    pub fn updates(&self, now: Instant) -> ToldUpdates {
        let own = OwnUpdates {
            note: self.note.clone(),
            updater: Box::new(Rc::clone(&self.unit)),
        };
        ToldUpdates::at_start(own, now)
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn untold(_told: Option<UpdateProgress>) {}

#[test]
fn a_wish_starts_the_update_and_tells_it_at_once() {
    let (lab, now) = (Lab::new(), Instant::now());
    let mut updates = lab.updates(now);
    assert_eq!(updates.time_to_look(now), None, "nothing to look at yet");
    updates.start(newer(), now, &untold);
    assert_eq!(*lab.unit.started.borrow(), [newer()]);
    assert_eq!(updates.told(), Some(downloading(newer())));
    assert_eq!(lab.note.read(), Some(downloading(newer())));
    assert_eq!(updates.time_to_look(now), Some(SECOND));
}

#[test]
fn a_second_wish_changes_nothing_while_the_update_goes_on() {
    let (lab, now) = (Lab::new(), Instant::now());
    let mut updates = lab.updates(now);
    updates.start(newer(), now, &untold);
    lab.note.write(installing(newer())).unwrap();
    let another = Version {
        patch: 77,
        ..newer()
    };
    updates.start(another, now, &untold);
    assert_eq!(*lab.unit.started.borrow(), [newer()]);
    assert_eq!(lab.note.read(), Some(installing(newer())));
    assert_eq!(updates.told(), Some(downloading(newer())));
    assert_eq!(updates.time_to_look(now), Some(SECOND));
}

#[test]
fn a_wish_while_the_last_update_still_ends_waits_for_its_turn() {
    let (lab, began) = (Lab::new(), Instant::now());
    lab.note
        .write(failed(newer(), UpdateFailure::DidNotStart))
        .unwrap();
    lab.unit.lives.set(true);
    let mut updates = lab.updates(began);
    updates.start(newer(), began, &untold);
    assert!(lab.unit.started.borrow().is_empty());
    assert_eq!(updates.time_to_look(began), Some(SECOND));
    updates.look(began + SECOND, &untold);
    assert_eq!(updates.time_to_look(began + SECOND), Some(SECOND));

    lab.unit.lives.set(false);
    updates.look(began + SECOND * 3 / 2, &untold);
    assert!(lab.unit.started.borrow().is_empty(), "too early");
    updates.look(began + 2 * SECOND, &untold);
    assert_eq!(*lab.unit.started.borrow(), [newer()]);
    assert_eq!(updates.told(), Some(downloading(newer())));
}

#[test]
fn of_waiting_wishes_the_newest_is_kept_and_a_later_start_replaces_it() {
    let newest = Version {
        minor: newer().minor + 1,
        ..newer()
    };
    let (lab, began) = (Lab::new(), Instant::now());
    lab.unit.lives.set(true);
    let mut updates = lab.updates(began);
    updates.start(newest, began, &untold);
    updates.start(newer(), began, &untold);
    lab.unit.lives.set(false);
    updates.look(began + SECOND, &untold);
    assert_eq!(*lab.unit.started.borrow(), [newest]);

    let (lab, began) = (Lab::new(), Instant::now());
    lab.unit.lives.set(true);
    let mut updates = lab.updates(began);
    updates.start(newer(), began, &untold);
    lab.unit.lives.set(false);
    updates.start(newest, began + SECOND / 2, &untold);
    lab.unit.lives.set(false);
    lab.note
        .write(failed(newest, UpdateFailure::Download))
        .unwrap();
    updates.look(began + 2 * SECOND, &untold);
    assert_eq!(*lab.unit.started.borrow(), [newest]);
    assert_eq!(updates.time_to_look(began + 2 * SECOND), None);
}

#[test]
fn a_wish_does_not_wait_for_ever() {
    let (lab, began) = (Lab::new(), Instant::now());
    lab.unit.lives.set(true);
    let mut updates = lab.updates(began);
    updates.start(newer(), began, &untold);
    updates.look(began + 359 * SECOND, &untold);
    assert!(updates.time_to_look(began + 359 * SECOND).is_some());
    updates.look(began + 360 * SECOND, &untold);
    assert_eq!(updates.time_to_look(began + 360 * SECOND), None);
}

#[test]
fn the_same_failure_twice_is_told_after_each_wish() {
    let (lab, now) = (Lab::new(), Instant::now());
    let mut updates = lab.updates(now);
    lab.unit.refuses.set(true);
    for _attempt in 0..2 {
        let heard = RefCell::new(Vec::new());
        updates.start(newer(), now, &|told| heard.borrow_mut().push(told));
        assert_eq!(*heard.borrow(), [Some(downloading(newer()))]);
        assert_eq!(updates.told(), Some(failed(newer(), UpdateFailure::Other)));
    }
}

#[test]
fn an_update_that_cannot_start_is_told_as_failed_and_may_be_asked_for_again() {
    let (lab, now) = (Lab::new(), Instant::now());
    let mut updates = lab.updates(now);
    lab.unit.refuses.set(true);
    updates.start(newer(), now, &untold);
    let failure = Some(failed(newer(), UpdateFailure::Other));
    assert_eq!(updates.told(), failure);
    assert_eq!(lab.note.read(), failure);
    assert_eq!(updates.time_to_look(now), None);

    lab.unit.refuses.set(false);
    updates.start(newer(), now, &untold);
    assert_eq!(updates.told(), Some(downloading(newer())));
}

#[test]
fn an_update_whose_note_cannot_be_written_goes_on_untold() {
    let (mut lab, now) = (Lab::new(), Instant::now());
    let no_folder = lab.folder.join("a file");
    fs::write(&no_folder, "").unwrap();
    lab.note = UpdateNote::in_file(Some(no_folder.join("update.json")));
    let mut updates = lab.updates(now);
    updates.start(newer(), now, &untold);
    assert_eq!(*lab.unit.started.borrow(), [newer()]);
    assert_eq!(updates.told(), None);
    assert_eq!(updates.time_to_look(now), None);
}

#[test]
fn the_note_is_looked_at_once_a_second_until_it_fails_or_is_gone() {
    let failure = failed(newer(), UpdateFailure::Signature);
    for end in [Some(failure), None] {
        let (lab, began) = (Lab::new(), Instant::now());
        let mut updates = lab.updates(began);
        updates.start(newer(), began, &untold);
        lab.note.write(installing(newer())).unwrap();

        updates.look(began + SECOND / 2, &untold);
        assert_eq!(updates.told(), Some(downloading(newer())), "too early");
        assert_eq!(updates.time_to_look(began + SECOND / 2), Some(SECOND / 2));
        updates.look(began + SECOND, &untold);
        assert_eq!(updates.told(), Some(installing(newer())));
        assert_eq!(updates.time_to_look(began + SECOND), Some(SECOND));

        match end {
            Some(failure) => lab.note.write(failure).unwrap(),
            None => lab.note.remove().unwrap(),
        }
        updates.look(began + 2 * SECOND, &untold);
        assert_eq!(updates.told(), end);
        assert_eq!(updates.time_to_look(began + 2 * SECOND), None);
    }
}

#[test]
fn an_update_without_an_end_is_given_up_after_six_minutes() {
    let (lab, began) = (Lab::new(), Instant::now());
    let mut updates = lab.updates(began);
    updates.start(newer(), began, &untold);
    updates.look(began + 359 * SECOND, &untold);
    assert_eq!(updates.told(), Some(downloading(newer())));
    updates.look(began + 360 * SECOND, &untold);
    let given_up = failed(newer(), UpdateFailure::Other);
    assert_eq!(updates.told(), Some(given_up));
    assert_eq!(updates.time_to_look(began + 360 * SECOND), None);
}

#[test]
fn at_the_start_the_note_is_told_kept_or_removed() {
    let own = own_version();
    let failure = failed(newer(), UpdateFailure::DidNotStart);
    let old_failure = failed(own, UpdateFailure::DidNotStart);
    for (note, lives, told, is_watched, is_kept) in [
        (failure, false, Some(failure), false, true),
        (failure, true, Some(failure), false, true),
        (old_failure, false, None, false, false),
        (downloading(own), true, None, false, false),
        (installing(own), true, None, false, true),
        (installing(own), false, None, false, false),
        (
            installing(newer()),
            true,
            Some(installing(newer())),
            true,
            true,
        ),
        (installing(newer()), false, None, false, false),
        (downloading(newer()), false, None, false, false),
    ] {
        let (lab, now) = (Lab::new(), Instant::now());
        lab.note.write(note).unwrap();
        lab.unit.lives.set(lives);
        let updates = lab.updates(now);
        let case = format!("{note:?}, the unit lives: {lives}");
        assert_eq!(updates.told(), told, "{case}");
        assert_eq!(updates.time_to_look(now).is_some(), is_watched, "{case}");
        assert_eq!(lab.note.read(), is_kept.then_some(note), "{case}");
    }
}
