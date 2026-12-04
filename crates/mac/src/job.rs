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
