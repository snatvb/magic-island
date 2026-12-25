use super::*;

struct Folder(PathBuf);

impl Folder {
    fn new(case: &str) -> Folder {
        let name = format!("magic-island-install Остров {case} {}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn swap(&self) -> ProgramSwap {
        let program = self.0.join("Magic Island.exe");
        fs::write(&program, "old").unwrap();
        ProgramSwap::for_running(&program)
    }

    fn files(&self) -> Vec<(String, String)> {
        let entries = fs::read_dir(&self.0).unwrap();
        let mut files: Vec<_> = entries
            .map(|entry| entry.unwrap())
            .map(|entry| {
                let text = fs::read_to_string(entry.path()).unwrap_or_default();
                (entry.file_name().into_string().unwrap(), text)
            })
            .collect();
        files.sort();
        files
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn file(name: &str, text: &str) -> (String, String) {
    (name.to_string(), text.to_string())
}

#[test]
fn an_install_puts_the_new_exe_in_place_and_keeps_the_old_one_aside() {
    let folder = Folder::new("good");
    install_over(&folder.swap(), b"new", &|| Ok(())).unwrap();
    let expected = [
        file("Magic Island.exe", "new"),
        file("magic-island.old.exe", "old"),
    ];
    assert_eq!(folder.files(), expected);
}

#[test]
fn an_error_before_the_quit_leaves_the_old_exe_alone_in_its_place() {
    let folder = Folder::new("no-supervisor");
    let refused = || Err(io::Error::other("refused"));
    let error = install_over(&folder.swap(), b"new", &refused).unwrap_err();
    assert_eq!(error.failure, UpdateFailure::Other);
    assert_eq!(error.reason, "cannot start the installer: refused");
    assert_eq!(folder.files(), [file("Magic Island.exe", "old")]);

    let folder = Folder::new("no-writing");
    let swap = folder.swap();
    fs::create_dir(&swap.staged).unwrap();
    let error = install_over(&swap, b"new", &|| Ok(())).unwrap_err();
    assert_eq!(error.failure, UpdateFailure::Replace);
    assert!(error.reason.starts_with("cannot write "), "{error:?}");
    assert_eq!(fs::read_to_string(&swap.running).unwrap(), "old");
    assert!(!swap.aside.exists());
}

#[test]
fn leftovers_are_gone_only_when_no_file_is_left() {
    let folder = Folder::new("leftovers");
    let swap = folder.swap();
    assert!(discard_leftovers(&swap));
    fs::write(&swap.aside, "old").unwrap();
    fs::write(&swap.staged, "new").unwrap();
    assert!(discard_leftovers(&swap));
    assert_eq!(folder.files(), [file("Magic Island.exe", "old")]);
    fs::create_dir(&swap.aside).unwrap();
    assert!(!discard_leftovers(&swap));
}

#[test]
fn the_old_app_is_the_process_with_the_name_of_our_program() {
    let this_test = std::env::current_exe().unwrap();
    let another_program = this_test.with_file_name("Magic Island.exe");
    let gone = {
        let mut child = Command::new("cmd.exe")
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        child.wait().unwrap();
        child.id()
    };
    let cases = [
        (std::process::id(), &this_test, false),
        (std::process::id(), &another_program, true),
        (gone, &this_test, true),
        (0, &this_test, true),
    ];
    for (id, program, is_gone) in cases {
        let mut handover = UpdateHandover::new(id, program.clone(), String::new()).unwrap();
        assert_eq!(handover.old_app_is_gone(), is_gone, "{id} {program:?}");
    }
}

#[test]
fn another_copy_runs_while_its_name_is_claimed() {
    let name = format!("Local\\magic-island-install-test-{}", std::process::id());
    let mut handover = UpdateHandover::new(0, PathBuf::from("a.exe"), name.clone()).unwrap();
    assert!(!handover.another_copy_runs());
    let copy = claim_instance(&name).unwrap();
    assert!(handover.another_copy_runs());
    drop(copy);
    assert!(!handover.another_copy_runs());
}
