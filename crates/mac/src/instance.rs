use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

pub struct InstanceGuard {
    lock: File,
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // A process spawned concurrently shares the open file description until its exec, so close alone can leave the lock held.
        unsafe {
            libc::flock(self.lock.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

pub fn claim_instance(name: &str) -> io::Result<Option<InstanceGuard>> {
    claim_in(&std::env::temp_dir(), name)
}

fn claim_in(dir: &Path, name: &str) -> io::Result<Option<InstanceGuard>> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(lock_path(dir, name))?;
    let locked = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if locked {
        return Ok(Some(InstanceGuard { lock: file }));
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        return Ok(None);
    }
    Err(error)
}

fn lock_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{}.lock", file_stem(name)))
}

fn file_stem(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_name(case: &str) -> String {
        format!("Local\\magic-island-test-{}-{case}", std::process::id())
    }

    #[test]
    fn a_first_claim_is_granted() {
        let name = test_name("first");
        assert!(claim_instance(&name).unwrap().is_some());
    }

    #[test]
    fn a_second_claim_while_the_first_lives_is_refused() {
        let name = test_name("held");
        let first = claim_instance(&name)
            .unwrap()
            .expect("the first claim is granted");
        assert!(claim_instance(&name).unwrap().is_none());
        drop(first);
    }

    #[test]
    fn a_claim_after_the_guard_is_dropped_is_granted() {
        let name = test_name("reclaim");
        let first = claim_instance(&name)
            .unwrap()
            .expect("the first claim is granted");
        drop(first);
        assert!(claim_instance(&name).unwrap().is_some());
    }

    #[test]
    fn the_lock_file_name_keeps_only_safe_characters() {
        assert_eq!(
            file_stem("Local\\magic-island-00ff"),
            "Local_magic-island-00ff"
        );
    }
}
