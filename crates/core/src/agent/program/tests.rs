use super::*;
use std::env;
#[cfg(unix)]
use std::fs;

const ROOT: &str = if cfg!(windows) { "C:\\" } else { "/" };

fn dir(name: &str) -> PathBuf {
    PathBuf::from(ROOT).join(name)
}

fn binary() -> String {
    format!("claude{}", env::consts::EXE_SUFFIX)
}

fn path_var(entries: &[PathBuf]) -> Option<OsString> {
    Some(env::join_paths(entries).expect("the entries join"))
}

fn exists_in(paths: Vec<PathBuf>) -> impl Fn(&Path) -> bool {
    move |path| paths.iter().any(|known| known == path)
}

#[test]
fn find_uses_a_path_directory_holding_claude() {
    assert_eq!(
        find_program(
            "claude",
            path_var(&[dir("a"), dir("b")]),
            None,
            exists_in(vec![dir("b").join(binary())]),
        ),
        Some(dir("b").join(binary()))
    );
}

#[test]
fn find_takes_the_earliest_path_directory() {
    assert_eq!(
        find_program(
            "claude",
            path_var(&[dir("a"), dir("b")]),
            None,
            exists_in(vec![dir("a").join(binary()), dir("b").join(binary())]),
        ),
        Some(dir("a").join(binary()))
    );
}

#[test]
fn find_skips_empty_path_entries() {
    assert_eq!(
        find_program(
            "claude",
            path_var(&[PathBuf::new(), PathBuf::new(), dir("b")]),
            None,
            exists_in(vec![dir("b").join(binary())]),
        ),
        Some(dir("b").join(binary()))
    );
}

#[test]
fn find_falls_back_to_the_user_profile() {
    let profile = dir("users").join("u");
    assert_eq!(
        find_program(
            "claude",
            path_var(&[dir("a")]),
            Some(profile.clone().into_os_string()),
            exists_in(vec![profile.join(".local").join("bin").join(binary())]),
        ),
        Some(profile.join(".local").join("bin").join(binary()))
    );
}

#[test]
fn find_prefers_path_over_the_user_profile() {
    let profile = dir("users").join("u");
    assert_eq!(
        find_program(
            "claude",
            path_var(&[dir("a")]),
            Some(profile.clone().into_os_string()),
            exists_in(vec![
                dir("a").join(binary()),
                profile.join(".local").join("bin").join(binary()),
            ]),
        ),
        Some(dir("a").join(binary()))
    );
}

#[test]
fn find_ignores_a_cmd_shim() {
    assert_eq!(
        find_program(
            "claude",
            path_var(&[dir("a")]),
            Some(dir("users").join("u").into_os_string()),
            exists_in(vec![dir("a").join("claude.cmd")]),
        ),
        None
    );
}

#[test]
fn find_without_environment_gives_nothing() {
    assert_eq!(
        find_program("claude", None, Some(OsString::new()), exists_in(Vec::new())),
        None
    );
    assert_eq!(
        find_program("claude", None, None, exists_in(Vec::new())),
        None
    );
    assert_eq!(
        find_program("claude", Some(OsString::new()), None, exists_in(Vec::new())),
        None
    );
}

#[cfg(unix)]
#[test]
fn find_accepts_a_symlink_to_the_binary() {
    let temp = TempDir::new("symlink");
    let real = temp.path.join("claude-2.1.0");
    fs::write(&real, "").unwrap();
    let bin = temp.path.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let link = bin.join(binary());
    std::os::unix::fs::symlink(&real, &link).unwrap();

    assert_eq!(
        find_program("claude", Some(bin.into_os_string()), None, |path| path
            .is_file()),
        Some(link)
    );
}

#[cfg(unix)]
struct TempDir {
    path: std::path::PathBuf,
}

#[cfg(unix)]
impl TempDir {
    fn new(name: &str) -> TempDir {
        let path = env::temp_dir().join(format!(
            "magic-island-claude-limits-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        TempDir { path }
    }
}

#[cfg(unix)]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
