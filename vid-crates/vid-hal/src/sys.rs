//! Small system queries.

use std::ffi::{CStr, CString};
use std::io::{Error, Result};
use std::sync::atomic::{AtomicBool, Ordering};

/// Kernel release and machine, such as `3.0.35-lab126 armv7l`.
pub fn kernel() -> Result<String> {
    // SAFETY: uname fills the zeroed structure with terminated strings.
    unsafe {
        let mut name: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut name) != 0 {
            return Err(Error::last_os_error());
        }
        let text = |field: *const libc::c_char| CStr::from_ptr(field).to_string_lossy().into_owned();
        Ok(format!("{} {}", text(name.release.as_ptr()), text(name.machine.as_ptr())))
    }
}

/// Free and total megabytes of the filesystem holding `path`.
pub fn disk_space(path: &str) -> Result<(u64, u64)> {
    let path = CString::new(path)?;
    // SAFETY: statvfs fills the zeroed structure.
    unsafe {
        let mut info: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(path.as_ptr(), &mut info) != 0 {
            return Err(Error::last_os_error());
        }
        let block = info.f_frsize as u64;
        Ok(((info.f_bavail as u64 * block) >> 20, (info.f_blocks as u64 * block) >> 20))
    }
}

/// True when this process runs as root.
pub fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}

/// Makes this thread yield to the one that handles touch and drawing.
pub fn lower_priority() {
    priority(10);
}

/// For work the reader waits for, though not on the thread that draws.
pub fn usual_priority() {
    priority(-5);
}

fn priority(nice: libc::c_int) {
    // SAFETY: on Linux, 0 means the calling thread. Failure only costs speed.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, nice) };
}

/// Lets this thread go before Amazon's programs, which run on the same processor.
/// What it starts from now on would do the same, unless it is told otherwise.
pub fn raise_priority() {
    priority(-10);
}

/// Writes everything to the disks that is still on its way there.
pub fn save_all() {
    // SAFETY: it takes nothing and always succeeds.
    unsafe { libc::sync() };
}

/// Has the processor run at its full speed, or as fast as it finds needed. Alone it
/// notices a tap only after most of the work is done. Lasts until the next start.
pub fn full_speed(on: bool) {
    let way = if on { "performance" } else { "ondemand" };
    // Failure only costs speed.
    let _ = std::fs::write("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", way);
}

/// Keeps this program itself in memory. Otherwise parts of it are dropped when
/// memory is short, and a tap has to wait until they are read from the drive.
pub fn stay_in_memory() {
    let (Ok(maps), Ok(own)) = (std::fs::read_to_string("/proc/self/maps"), std::env::current_exe()) else { return };
    for line in maps.lines().filter(|line| line.ends_with(&*own.to_string_lossy())) {
        let range = line.split(' ').next().and_then(|range| range.split_once('-'));
        let ends =
            range.and_then(|(a, b)| Some((usize::from_str_radix(a, 16).ok()?, usize::from_str_radix(b, 16).ok()?)));
        if let Some((from, to)) = ends {
            // A little at a time, because the program cannot get memory meanwhile.
            for part in (from..to).step_by(256 << 10) {
                // SAFETY: mlock only reads the pages, which belong to this program for
                // as long as it runs. Failure only costs speed.
                unsafe { libc::mlock(part as *const libc::c_void, (to - part).min(256 << 10)) };
            }
        }
    }
}

/// The programs that use the processor most, for the log: watches for some
/// seconds, and gives hundredths of all the time.
pub fn busiest(during: std::time::Duration) -> Vec<(String, u64)> {
    let read = || -> std::collections::HashMap<String, u64> {
        let folders = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        let stats = folders.filter_map(|folder| std::fs::read_to_string(folder.path().join("stat")).ok());
        let mut all = std::collections::HashMap::new();
        for stat in stats {
            // The name is in brackets and can hold anything.
            let Some((name, rest)) = stat.split_once('(').and_then(|(_, rest)| rest.rsplit_once(')')) else { continue };
            let times = rest.split_whitespace().skip(11).take(2).filter_map(|time| time.parse::<u64>().ok());
            *all.entry(name.to_owned()).or_default() += times.sum::<u64>();
        }
        all
    };
    let before = read();
    std::thread::sleep(during);
    // The kernel counts hundredths of a second.
    let all = (during.as_millis() as u64 / 10).max(1);
    let used = |(name, time): (String, u64)| {
        let part = time.saturating_sub(before.get(&name).copied().unwrap_or(0)) * 100 / all;
        (part > 0).then_some((name, part))
    };
    let mut used: Vec<(String, u64)> = read().into_iter().filter_map(used).collect();
    used.sort_by_key(|(_, part)| std::cmp::Reverse(*part));
    used.truncate(8);
    used
}

static STOP: AtomicBool = AtomicBool::new(false);

/// Lets the program finish in its own time when it is told to stop.
pub fn stop_gently() {
    extern "C" fn told(_: libc::c_int) {
        STOP.store(true, Ordering::Relaxed);
    }
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only stores to an atomic, which is allowed in one.
        unsafe { libc::signal(signal, told as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

/// Makes a program started from this one end when this one does.
pub fn end_with_me(command: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::unix::process::CommandExt;
    // SAFETY: prctl is a plain system call, which is allowed between fork and exec.
    unsafe {
        command.pre_exec(|| match libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM as libc::c_ulong) {
            0 => Ok(()),
            _ => Err(Error::last_os_error()),
        })
    }
}

/// True once the program has been told to stop.
pub fn told_to_stop() -> bool {
    STOP.load(Ordering::Relaxed)
}

/// The most memory this program has used, in megabytes.
pub fn peak_memory_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find(|line| line.starts_with("VmHWM"));
    line.and_then(|line| line.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024
}
