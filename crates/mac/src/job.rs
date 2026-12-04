use std::io;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};

pub struct KillOnCloseJob {
    group: libc::pid_t,
}

impl KillOnCloseJob {
    pub fn terminate(&self) -> io::Result<()> {
        if unsafe { libc::killpg(self.group, libc::SIGKILL) } == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        let _ = self.terminate();
    }
}

pub struct SpawnedTree {
    pub child: Child,
    pub job: Option<KillOnCloseJob>,
}

pub fn spawn_tree(command: &mut Command) -> io::Result<SpawnedTree> {
    let child = command.process_group(0).spawn()?;
    let job = libc::pid_t::try_from(child.id())
        .ok()
        .map(|group| KillOnCloseJob { group });
    Ok(SpawnedTree { child, job })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::thread;
    use std::time::{Duration, Instant};

    const POLL: Duration = Duration::from_millis(50);
    const DEADLINE: Duration = Duration::from_secs(5);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let path = std::env::temp_dir()
                .join(format!("magic-island-job-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            TempDir { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct Leftovers {
        pids: Vec<libc::pid_t>,
    }

    impl Leftovers {
        fn new() -> Leftovers {
            Leftovers { pids: Vec::new() }
        }

        fn track(&mut self, pid: u32) {
            self.pids.push(pid as libc::pid_t);
        }
    }

    impl Drop for Leftovers {
        fn drop(&mut self) {
            for pid in self.pids.iter().copied().filter(|pid| alive(*pid as u32)) {
                unsafe {
                    libc::kill(pid, libc::SIGKILL);
                }
            }
        }
    }

    fn sh(script: &str) -> SpawnedTree {
        spawn_tree(Command::new("sh").args(["-c", script])).expect("sh starts")
    }

    fn alive(pid: u32) -> bool {
        unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
    }

    fn wait_until_gone(pid: u32) {
        let deadline = Instant::now() + DEADLINE;
        while alive(pid) {
            assert!(Instant::now() < deadline, "process {pid} is still alive");
            thread::sleep(POLL);
        }
    }

    fn wait_until_exited(child: &mut Child) {
        let deadline = Instant::now() + DEADLINE;
        while child.try_wait().expect("the child can be polled").is_none() {
            assert!(Instant::now() < deadline, "the child is still running");
            thread::sleep(POLL);
        }
    }

    fn wait_for_pid_file(path: &Path) -> u32 {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Ok(text) = fs::read_to_string(path)
                && let Ok(pid) = text.trim().parse::<u32>()
                && pid > 0
            {
                return pid;
            }
            assert!(
                Instant::now() < deadline,
                "{} never held a pid",
                path.display()
            );
            thread::sleep(POLL);
        }
    }

    #[test]
    fn terminating_the_job_ends_the_whole_tree() {
        let dir = TempDir::new("terminate");
        let pid_file = dir.path.join("orphan.txt");
        let mut leftovers = Leftovers::new();
        let SpawnedTree { mut child, job } = sh(&format!(
            "(sleep 60 & echo $! > '{}'); sleep 60",
            pid_file.display()
        ));
        leftovers.track(child.id());
        let orphan = wait_for_pid_file(&pid_file);
        leftovers.track(orphan);
        let job = job.expect("the job is created");

        job.terminate().expect("the job terminates");

        wait_until_exited(&mut child);
        wait_until_gone(orphan);
    }

    #[test]
    fn dropping_the_job_ends_its_process() {
        let mut leftovers = Leftovers::new();
        let SpawnedTree { mut child, job } = sh("sleep 60");
        leftovers.track(child.id());
        assert!(alive(child.id()), "the sleeper runs before the job closes");

        drop(job);

        wait_until_exited(&mut child);
    }

    #[test]
    fn dropping_the_job_ends_a_grandchild_left_behind() {
        let dir = TempDir::new("orphan");
        let pid_file = dir.path.join("orphan.txt");
        let mut leftovers = Leftovers::new();
        let SpawnedTree { mut child, job } =
            sh(&format!("sleep 60 & echo $! > '{}'", pid_file.display()));
        wait_until_exited(&mut child);
        let orphan = wait_for_pid_file(&pid_file);
        leftovers.track(orphan);
        assert!(alive(orphan), "the grandchild outlives its parent");

        drop(job);

        wait_until_gone(orphan);
    }

    #[test]
    fn two_jobs_end_only_their_own_processes() {
        let mut leftovers = Leftovers::new();
        let SpawnedTree {
            child: mut first_child,
            job: first_job,
        } = sh("sleep 60");
        leftovers.track(first_child.id());
        let SpawnedTree {
            child: mut second_child,
            job: second_job,
        } = sh("sleep 60");
        leftovers.track(second_child.id());

        drop(first_job);
        wait_until_exited(&mut first_child);

        assert!(
            alive(second_child.id()),
            "the second sleeper died with the first job"
        );
        drop(second_job);
        wait_until_exited(&mut second_child);
    }
}
