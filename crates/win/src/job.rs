use std::io;
use std::os::windows::io::{AsRawHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows::core::{PCWSTR, Result};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct KillOnCloseJob {
    handle: HANDLE,
}

pub struct SpawnedTree {
    pub child: Child,
    pub job: Option<KillOnCloseJob>,
}

pub fn spawn_tree(command: &mut Command) -> io::Result<SpawnedTree> {
    let child = command.creation_flags(CREATE_NO_WINDOW).spawn()?;
    let job = join_kill_job(&child);
    Ok(SpawnedTree { child, job })
}

fn join_kill_job(child: &Child) -> Option<KillOnCloseJob> {
    let job = KillOnCloseJob::new().ok()?;
    job.assign(child.as_raw_handle()).ok()?;
    Some(job)
}

impl KillOnCloseJob {
    pub fn new() -> Result<KillOnCloseJob> {
        let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }?;
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                ..Default::default()
            },
            ..Default::default()
        };
        let outcome = unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const core::ffi::c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if outcome.is_err() {
            unsafe {
                let _ = CloseHandle(handle);
            }
        }
        outcome.map(|()| KillOnCloseJob { handle })
    }

    pub fn assign(&self, process: RawHandle) -> Result<()> {
        unsafe { AssignProcessToJobObject(self.handle, HANDLE(process)) }
    }

    pub fn terminate(&self) -> Result<()> {
        unsafe { TerminateJobObject(self.handle, 1) }
    }
}

impl Drop for KillOnCloseJob {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use std::thread;
    use std::time::{Duration, Instant};

    const POLL: Duration = Duration::from_millis(50);
    const KILL_DEADLINE: Duration = Duration::from_secs(2);
    const START_DEADLINE: Duration = Duration::from_secs(8);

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

    struct Guard {
        children: Vec<Child>,
        pids: Vec<u32>,
    }

    impl Guard {
        fn new() -> Guard {
            Guard {
                children: Vec::new(),
                pids: Vec::new(),
            }
        }

        fn adopt(&mut self, child: Child) {
            self.children.push(child);
        }

        fn track(&mut self, pid: u32) {
            self.pids.push(pid);
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            for pid in self.pids.iter().copied().filter(|pid| alive(*pid)) {
                let _ = Command::new("taskkill")
                    .args(["/F", "/PID", &pid.to_string()])
                    .output();
            }
            for child in &mut self.children {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn powershell(command: &str) -> Child {
        Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", command])
            .spawn()
            .expect("powershell starts")
    }

    fn detached_sleeping_powershell(pid_file: &Path) -> String {
        let file = pid_file.display().to_string();
        format!(
            "$info = New-Object System.Diagnostics.ProcessStartInfo 'powershell.exe', \
             '-NoProfile -NonInteractive -Command \"Set-Content -Path ''{file}'' -Value $PID; \
             Start-Sleep 60\"'\n\
             $info.UseShellExecute = $false\n\
             $gc = [System.Diagnostics.Process]::Start($info)\n\
             Set-Content -Path '{file}' -Value $gc.Id\n"
        )
    }

    fn alive(pid: u32) -> bool {
        let output = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .expect("tasklist runs");
        String::from_utf8_lossy(&output.stdout).contains(&format!("\"{pid}\""))
    }

    fn wait_until_gone(pid: u32, within: Duration) {
        let deadline = Instant::now() + within;
        while alive(pid) {
            assert!(Instant::now() < deadline, "process {pid} is still alive");
            thread::sleep(POLL);
        }
    }

    fn wait_for_pid_file(path: &Path) -> u32 {
        let deadline = Instant::now() + START_DEADLINE;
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
    fn closing_the_job_ends_the_assigned_process() {
        let mut guard = Guard::new();
        let job = KillOnCloseJob::new().expect("the job is created");
        let sleeper = powershell("Start-Sleep -Seconds 60");
        let pid = sleeper.id();
        job.assign(sleeper.as_raw_handle())
            .expect("the sleeper joins the job");
        guard.adopt(sleeper);
        drop(job);
        wait_until_gone(pid, KILL_DEADLINE);
    }

    #[test]
    fn terminating_the_job_ends_the_whole_tree() {
        let dir = TempDir::new("terminate");
        let mut guard = Guard::new();
        let job = KillOnCloseJob::new().expect("the job is created");
        let parent = powershell(&detached_sleeping_powershell(
            &dir.path.join("grandchild.txt"),
        ));
        let parent_pid = parent.id();
        job.assign(parent.as_raw_handle())
            .expect("the parent joins the job");
        guard.adopt(parent);
        let grandchild_pid = wait_for_pid_file(&dir.path.join("grandchild.txt"));
        guard.track(grandchild_pid);
        job.terminate().expect("the job terminates");
        wait_until_gone(parent_pid, KILL_DEADLINE);
        wait_until_gone(grandchild_pid, KILL_DEADLINE);
    }

    #[test]
    fn closing_the_job_ends_a_grandchild_left_behind() {
        let dir = TempDir::new("orphan");
        let mut guard = Guard::new();
        let job = KillOnCloseJob::new().expect("the job is created");
        let parent = powershell(&detached_sleeping_powershell(
            &dir.path.join("grandchild.txt"),
        ));
        let parent_pid = parent.id();
        job.assign(parent.as_raw_handle())
            .expect("the parent joins the job");
        guard.adopt(parent);
        let grandchild_pid = wait_for_pid_file(&dir.path.join("grandchild.txt"));
        guard.track(grandchild_pid);
        wait_until_gone(parent_pid, START_DEADLINE);
        drop(job);
        wait_until_gone(grandchild_pid, KILL_DEADLINE);
    }

    #[test]
    fn two_jobs_end_only_their_own_processes() {
        let mut guard = Guard::new();
        let first = KillOnCloseJob::new().expect("the first job is created");
        let second = KillOnCloseJob::new().expect("the second job is created");
        let first_sleeper = powershell("Start-Sleep -Seconds 60");
        let first_pid = first_sleeper.id();
        first
            .assign(first_sleeper.as_raw_handle())
            .expect("the first sleeper joins the first job");
        guard.adopt(first_sleeper);
        let second_sleeper = powershell("Start-Sleep -Seconds 60");
        let second_pid = second_sleeper.id();
        second
            .assign(second_sleeper.as_raw_handle())
            .expect("the second sleeper joins the second job");
        guard.adopt(second_sleeper);
        drop(first);
        wait_until_gone(first_pid, KILL_DEADLINE);
        assert!(
            alive(second_pid),
            "the second sleeper died with the first job"
        );
        drop(second);
        wait_until_gone(second_pid, KILL_DEADLINE);
    }
}
