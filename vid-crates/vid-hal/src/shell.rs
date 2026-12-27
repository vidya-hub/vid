//! Runs one command that the reader has typed. On the Kindle it runs as a user of its
//! own, who may look at things but not change the system, and it cannot use up the
//! memory or the processor.

use std::io::{PipeReader, Result, pipe};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Nobody else on the Kindle has this number, so whatever runs under it is ours.
#[cfg(target_os = "linux")]
const USER: u32 = 4780;

/// A command and everything it has started.
pub struct Job {
    child: Option<Child>,
    group: i32,
}

/// Starts a command in a folder. What it says comes out of the pipe.
pub fn start(command: &str, folder: &Path) -> Result<(Job, PipeReader)> {
    let (output, input) = pipe()?;
    let mut shell = Command::new("/bin/sh");
    shell.arg("-c").arg(command).current_dir(folder).env_clear();
    shell.envs([("PATH", "/usr/local/bin:/bin:/usr/bin:/usr/sbin:/sbin"), ("TERM", "dumb"), ("COLUMNS", "55")]);
    shell.env("HOME", folder).stdin(Stdio::null()).stdout(input.try_clone()?).stderr(input).process_group(0);
    #[cfg(target_os = "linux")]
    if crate::sys::is_root() {
        shell.uid(USER).gid(USER);
    }
    // SAFETY: between fork and exec only system calls are made, which is allowed there.
    unsafe {
        shell.pre_exec(|| {
            limit();
            Ok(())
        });
    }
    let child = shell.spawn()?;
    // `shell` still has the way into the pipe, which would never end otherwise.
    drop(shell);
    let group = child.id() as i32;
    // Should memory run out, this goes first. The kernel then leaves vid alone.
    #[cfg(target_os = "linux")]
    let _ = std::fs::write(format!("/proc/{group}/oom_score_adj"), "1000");
    Ok((Job { child: Some(child), group }, output))
}

/// Keeps a command from taking the whole machine. What cannot be set is left out.
fn limit() {
    let set = |what, most| {
        let limit = libc::rlimit { rlim_cur: most, rlim_max: most };
        // SAFETY: the limit is a live structure.
        unsafe { libc::setrlimit(what, &limit) };
    };
    set(libc::RLIMIT_CORE, 0);
    set(libc::RLIMIT_CPU, 600);
    set(libc::RLIMIT_NOFILE, 128);
    #[cfg(target_os = "linux")]
    {
        set(libc::RLIMIT_AS, 128 << 20);
        set(libc::RLIMIT_FSIZE, 256 << 20);
        set(libc::RLIMIT_NPROC, 64);
    }
    // SAFETY: 0 means this process.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) };
}

impl Job {
    /// None while it runs, and then what it ended with, or the signal that ended it.
    /// Whatever it has left behind is ended as well.
    pub fn ended(&mut self) -> Option<std::result::Result<i32, i32>> {
        let status = self.child.as_mut()?.try_wait().ok()??;
        self.child = None;
        self.kill();
        Some(status.code().ok_or(status.signal().unwrap_or(0)))
    }

    /// Asks it to end.
    pub fn stop(&self) {
        self.signal(libc::SIGTERM);
    }

    /// Ends it and everything it has started, whether they like it or not.
    pub fn kill(&self) {
        self.signal(libc::SIGKILL);
        #[cfg(target_os = "linux")]
        if crate::sys::is_root() {
            // Those that have left the group still have the user.
            for process in std::fs::read_dir("/proc").into_iter().flatten().flatten() {
                use std::os::unix::fs::MetadataExt;
                let Some(id) = process.file_name().to_str().and_then(|name| name.parse::<i32>().ok()) else {
                    continue;
                };
                if process.metadata().is_ok_and(|about| about.uid() == USER) {
                    // SAFETY: sending a signal touches no memory of ours.
                    unsafe { libc::kill(id, libc::SIGKILL) };
                }
            }
        }
    }

    fn signal(&self, signal: i32) {
        // SAFETY: sending a signal touches no memory of ours.
        unsafe { libc::kill(-self.group, signal) };
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            self.kill();
            // The kernel keeps its number until somebody has asked how it ended.
            std::thread::spawn(move || child.wait());
        }
    }
}
